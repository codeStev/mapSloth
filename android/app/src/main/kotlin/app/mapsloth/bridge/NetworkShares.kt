package app.mapsloth.bridge

import android.os.SystemClock
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File
import java.io.FileNotFoundException
import java.io.IOException
import java.security.GeneralSecurityException
import java.util.concurrent.ConcurrentHashMap

/** SMB's own port, left out of addresses. */
private const val SMB_PORT = "445"

/** How long an unreachable server isn't asked again: each try takes seconds, and a map has many images. */
private const val PAUSE_MILLIS = 30_000L

/** How long a server that didn't answer gets before it counts as unreachable: Wi-Fi drops out for moments. */
private const val HICCUP_MILLIS = 2_000L

/** How much of a file is copied at once, in bytes. */
private const val BLOCK = 1 shl 20

/** A server the user connected to, and what was imported from it: paths of folders and packs. */
data class KnownServer(val server: Server, val places: List<String>)

/** A folder of [server] being looked at: [path] ("": its shares), and what is there. */
data class ShareFolder(val server: Server, val path: String, val entries: List<ShareEntry>)

/**
 * The servers asset packs come from (ADR-0117, ADR-0129). They are kept in
 * [vault], [found] imports packs by their addresses, [foundMods] installs
 * mods by theirs (ADR-0135), [say] tells the user that a server is gone.
 */
class NetworkShares(
    private val client: ShareClient,
    vault: Vault,
    private val found: (List<String>) -> Unit,
    private val io: CoroutineDispatcher = Dispatchers.IO,
    private val foundMods: suspend (List<String>) -> Unit = {},
    private val say: (String) -> Unit,
) : PackFiles {
    private val logins = ServerLogins(vault)

    /** The servers, the last added one last. */
    var all by mutableStateOf(logins.kept())
        private set

    /** What is looked for. */
    var sought by mutableStateOf(Sought.PACKS)
        private set

    /** The folder being looked at, if any. */
    var shown by mutableStateOf<ShareFolder?>(null)
        private set

    /** The paths ticked for importing, in any folder of the server looked at. */
    var picked by mutableStateOf(emptySet<String>())
        private set

    /** A server is being asked. */
    var busy by mutableStateOf(false)
        private set

    /** What is being done, or how the last question went, if there is something to say. */
    var note by mutableStateOf<String?>(null)
        private set

    /** Unreachable servers, and when they were asked last. */
    private val offline = ConcurrentHashMap<String, Long>()

    /** From now on, [what] is looked for. */
    fun seek(what: Sought) {
        leave()
        sought = what
    }

    /** Connects to [address] (`nas`, or `nas/maps` to start there) and shows what is there; keeps the login then. */
    suspend fun connect(address: String, port: String, user: String, password: String) {
        val parts = address.trim().replace('\\', '/').removePrefix("smb:").split('/').filter { it.isNotBlank() }
        val host = parts.firstOrNull()
        if (host == null) {
            note = "Enter the server's name or IP address."
            return
        }
        val at = when (port.trim()) {
            "" -> host
            SMB_PORT -> host.substringBefore(':')
            else -> "${host.substringBefore(':')}:${port.trim()}"
        }
        val server = Server(at, user.trim(), password)
        asking {
            show(server, parts.drop(1).joinToString("/"))
            val places = all.find { it.server.host == at }?.places.orEmpty()
            keep(all.filter { it.server.host != at } + KnownServer(server, places))
        }
    }

    /** Shows the folder [path] of [server]. What is ticked there stays so. */
    suspend fun browse(server: Server, path: String = "") {
        asking { show(server, path) }
    }

    /** Shows the folder the shown one is in. */
    suspend fun up() {
        shown?.let { browse(it.server, it.path.substringBeforeLast('/', "")) }
    }

    /** Back to the servers. */
    fun leave() {
        shown = null
        picked = emptySet()
        note = null
    }

    /** Ticks the folder or file at [path], or takes the tick away. */
    fun pick(path: String) {
        picked = if (path in picked) picked - path else picked + path
    }

    /** Imports what is ticked, folders with all packs (or mods) in them. Whether there were any. */
    suspend fun importPicked(): Boolean {
        val server = shown?.server ?: return false
        val places = picked.sorted()
        val done = if (sought == Sought.MODS) install(server, places) else import(server, places)
        return done.also { if (it) leave() }
    }

    /** Mods are copied from [server], so nothing about where they were is kept. */
    private suspend fun install(server: Server, places: List<String>): Boolean {
        var done = false
        asking("Copying mods…") {
            val mods = find(server, places)
            if (mods.isEmpty()) return@asking
            foundMods(mods)
            done = true
        }
        return done
    }

    /** The addresses of what is sought at [places]; says so if there is nothing. */
    private suspend fun find(server: Server, places: List<String>): List<String> {
        val found = withContext(io) { places.flatMap { filesAt(server, it) } }.distinct()
        offline.remove(server.host)
        if (found.isEmpty()) note = "There are no ${sought.word}s (${sought.extensions.joinToString()})."
        return found.map(server::address)
    }

    /** Imports again what was imported from [known]: new packs come in, missing images are tried again. */
    suspend fun refresh(known: KnownServer): Boolean = import(known.server, known.places)

    /** The library skips the packs it has. */
    private suspend fun import(server: Server, places: List<String>): Boolean {
        var packs = emptyList<String>()
        asking("Looking for packs…") {
            packs = find(server, places)
            if (packs.isNotEmpty()) {
                keep(all.map { if (it.server.host == server.host) it.copy(places = joined(it.places, places)) else it })
                found(packs)
            }
        }
        return packs.isNotEmpty()
    }

    /** What is sought at [place], none if it was moved away since. */
    private fun filesAt(server: Server, place: String): List<String> = try {
        if (sought.takes(place)) listOf(place) else client.find(server, place, sought.extensions)
    } catch (_: FileNotFoundException) {
        emptyList()
    }

    /** Both, without what lies in a folder that is there itself. */
    private fun joined(old: List<String>, new: List<String>): List<String> {
        val places = (old + new).distinct()
        return places.filter { place -> places.none { place.startsWith("$it/") } }
    }

    private suspend fun show(server: Server, path: String) {
        val entries = withContext(io) { if (path.isEmpty()) sharesOf(server) else client.list(server, path) }
        offline.remove(server.host)
        if (shown?.server != server) picked = emptySet()
        val order = compareBy<ShareEntry>({ !it.folder }, { !sought.takes(it) }, { it.name.lowercase() })
        shown = ShareFolder(server, path, entries.sortedWith(order))
    }

    /** The shares of [server]; if it doesn't tell them, those packs were imported from. */
    private fun sharesOf(server: Server): List<ShareEntry> = try {
        client.list(server, "")
    } catch (e: UnlistedException) {
        val places = all.find { it.server.host == server.host }?.places.orEmpty()
        val names = places.map { it.substringBefore('/') }.distinct()
        names.ifEmpty { throw e }.map { ShareEntry(it, it, folder = true) }
    }

    /** Runs [ask] unless a server is being asked already; meanwhile the [note] is [doing], then what went wrong. */
    private suspend fun asking(doing: String? = null, ask: suspend () -> Unit) {
        if (busy) return
        busy = true
        note = doing
        try {
            ask()
            if (note == doing) note = null
        } catch (e: IOException) {
            note = e.message
        } catch (e: GeneralSecurityException) {
            note = "Couldn't keep the login: ${e.message}"
        } finally {
            busy = false
        }
    }

    /** Forgets [known] and its login. The library keeps its packs, as missing ones. */
    fun remove(known: KnownServer) {
        note = null
        try {
            keep(all - known)
        } catch (e: GeneralSecurityException) {
            note = "Couldn't remove it: ${e.message}"
        }
    }

    override fun keep(uri: String): String = uri

    override fun size(address: String): Long = ask(address, client::size)

    override fun read(address: String, offset: Long, length: Int): ByteArray =
        ask(address) { server, path -> client.read(server, path, offset, length) }

    override fun copy(uri: String, folder: File, most: Long): File {
        val copy = File(folder, uri.substringAfterLast('/'))
        val size = size(uri)
        if (size > most) throw IOException("${copy.name} is too large")
        copy.outputStream().use { to ->
            for (at in 0 until size step BLOCK.toLong()) {
                to.write(read(uri, at, minOf(size - at, BLOCK.toLong()).toInt()))
            }
        }
        return copy
    }

    /** Asks the server that [address] is on, unless it was just unreachable. */
    private fun <T> ask(address: String, ask: (Server, String) -> T): T {
        val (server, path) = located(address)
        val since = offline[server.host]
        if (since != null && SystemClock.elapsedRealtime() - since < PAUSE_MILLIS) {
            throw OfflineException("${server.host} can't be reached")
        }
        try {
            return patiently { ask(server, path) }.also { offline.remove(server.host) }
        } catch (e: OfflineException) {
            if (offline.put(server.host, SystemClock.elapsedRealtime()) == null) {
                say(
                    "${server.host} can't be reached: images not used before are missing. " +
                        "Once it is back: Library › Network shares… › Refresh",
                )
            }
            throw e
        }
    }

    /** Asks once more after a moment if the server can't be reached: an import would fail for all packs left. */
    private fun <T> patiently(ask: () -> T): T = try {
        ask()
    } catch (_: OfflineException) {
        Thread.sleep(HICCUP_MILLIS)
        ask()
    }

    private fun located(address: String): Pair<Server, String> = all.firstNotNullOfOrNull { known ->
        known.server.path(address)?.let { known.server to it }
    } ?: throw FileNotFoundException("its network share was removed")

    private fun keep(servers: List<KnownServer>) {
        logins.keep(servers)
        all = servers
    }
}
