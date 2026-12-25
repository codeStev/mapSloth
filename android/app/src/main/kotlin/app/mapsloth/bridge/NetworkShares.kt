package app.mapsloth.bridge

import android.os.SystemClock
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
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

/** A server the user connected to, and what was imported from it: paths of folders and packs. */
data class KnownServer(val server: Server, val places: List<String>)

/** A folder of [server] being looked at: [path] ("": its shares), and what is there. */
data class ShareFolder(val server: Server, val path: String, val entries: List<ShareEntry>)

/**
 * The servers asset packs come from (ADR-0117, ADR-0129). They are kept in
 * [vault], [found] imports packs by their addresses, [say] tells the user
 * that a server is gone.
 */
class NetworkShares(
    private val client: ShareClient,
    vault: Vault,
    private val found: (List<String>) -> Unit,
    private val io: CoroutineDispatcher = Dispatchers.IO,
    private val say: (String) -> Unit,
) : PackFiles {
    private val logins = ServerLogins(vault)

    /** The servers, the last added one last. */
    var all by mutableStateOf(logins.kept())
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

    /** Ticks the folder or pack at [path], or takes the tick away. */
    fun pick(path: String) {
        picked = if (path in picked) picked - path else picked + path
    }

    /** Imports what is ticked, folders with all packs in them. Whether there were packs. */
    suspend fun importPicked(): Boolean {
        val server = shown?.server ?: return false
        return import(server, picked.sorted()).also { if (it) leave() }
    }

    /** Imports again what was imported from [known]: new packs come in, missing images are tried again. */
    suspend fun refresh(known: KnownServer): Boolean = import(known.server, known.places)

    /** The library skips the packs it has. */
    private suspend fun import(server: Server, places: List<String>): Boolean {
        var packs = emptyList<String>()
        asking("Looking for packs…") {
            packs = withContext(io) { places.flatMap { packsAt(server, it) } }.distinct()
            offline.remove(server.host)
            if (packs.isEmpty()) {
                note = "There are no Dungeondraft packs ($PACK)."
            } else {
                keep(all.map { if (it.server.host == server.host) it.copy(places = joined(it.places, places)) else it })
                found(packs.map(server::address))
            }
        }
        return packs.isNotEmpty()
    }

    /** The packs at [place], none if it was moved away since. */
    private fun packsAt(server: Server, place: String): List<String> = try {
        if (place.endsWith(PACK, ignoreCase = true)) listOf(place) else client.find(server, place, PACK)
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
        shown = ShareFolder(server, path, entries.sortedWith(compareBy({ !it.folder }, { !it.pack }, { it.name.lowercase() })))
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
