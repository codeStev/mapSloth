package app.mapsloth.bridge

import android.os.SystemClock
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import java.io.FileNotFoundException
import java.io.IOException
import java.security.GeneralSecurityException
import java.util.concurrent.ConcurrentHashMap

/** The secret all shares are kept in, with their logins. */
private const val SECRET = "network-shares"

private const val PACK = ".dungeondraft_pack"

/** How long an unreachable server isn't asked again: each try takes seconds, and a map has many images. */
private const val PAUSE_MILLIS = 30_000L

/**
 * The network shares asset packs come from (ADR-0117). They are kept in
 * [vault], [found] imports the packs of one, [say] tells the user that a
 * server is gone.
 */
class NetworkShares(
    private val client: ShareClient,
    private val vault: Vault,
    private val found: (List<String>) -> Unit,
    private val io: CoroutineDispatcher = Dispatchers.IO,
    private val say: (String) -> Unit,
) : PackFiles {
    /** The shares, the last added one last. */
    var all by mutableStateOf(kept())
        private set

    /** A share is being asked for its packs. */
    var busy by mutableStateOf(false)
        private set

    /** How the last connection went, if there is something to say. */
    var note by mutableStateOf<String?>(null)
        private set

    /** Unreachable servers, and when they were asked last. */
    private val offline = ConcurrentHashMap<String, Long>()

    /** Connects to the share at [address] and imports its packs; keeps it if that works. */
    suspend fun add(address: String, user: String, password: String): Boolean {
        val share = Share.at(address, user, password)
        if (share == null) {
            note = "The address needs a server and a share, like nas/maps."
            return false
        }
        return import(share)
    }

    /** Imports the packs of [share]; those the library has are skipped, and its missing images tried again. */
    suspend fun import(share: Share): Boolean {
        if (busy) return false
        busy = true
        note = null
        try {
            val packs = withContext(io) { client.list(share, PACK) }
            offline.remove(share.server)
            keep(all.filter { it.address != share.address } + share)
            if (packs.isEmpty()) note = "Connected, but there are no Dungeondraft packs ($PACK)." else found(packs)
            return packs.isNotEmpty()
        } catch (e: IOException) {
            note = e.message
        } catch (e: GeneralSecurityException) {
            note = "Couldn't keep the login: ${e.message}"
        } finally {
            busy = false
        }
        return false
    }

    /** Forgets [share] and its login. The library keeps its packs, as missing ones. */
    fun remove(share: Share) {
        note = null
        try {
            keep(all - share)
        } catch (e: GeneralSecurityException) {
            note = "Couldn't remove it: ${e.message}"
        }
    }

    override fun keep(uri: String): String = uri

    override fun size(address: String): Long = ask(address) { client.size(it, address) }

    override fun read(address: String, offset: Long, length: Int): ByteArray =
        ask(address) { client.read(it, address, offset, length) }

    /** Asks the share that [address] is in, unless its server was just unreachable. */
    private fun <T> ask(address: String, ask: (Share) -> T): T {
        val share = shareOf(address)
        val since = offline[share.server]
        if (since != null && SystemClock.elapsedRealtime() - since < PAUSE_MILLIS) {
            throw OfflineException("${share.server} can't be reached")
        }
        try {
            return ask(share).also { offline.remove(share.server) }
        } catch (e: OfflineException) {
            if (offline.put(share.server, SystemClock.elapsedRealtime()) == null) {
                say(
                    "${share.server} can't be reached: images not used before are missing. " +
                        "Once it is back: Library › Network share… › Import",
                )
            }
            throw e
        }
    }

    private fun shareOf(address: String): Share =
        all.filter { address.startsWith("${it.address}/") }.maxByOrNull { it.address.length }
            ?: throw FileNotFoundException("its network share was removed")

    private fun keep(shares: List<Share>) {
        val entries = shares.map {
            JSONObject(mapOf("address" to it.address, "user" to it.user, "password" to it.password))
        }
        vault.set(SECRET, JSONArray(entries).toString())
        all = shares
    }

    /** The shares in the vault; none if it can't be opened (a restored backup lacks the key). */
    private fun kept(): List<Share> = try {
        val entries = JSONArray(vault.get(SECRET) ?: "[]")
        (0 until entries.length()).map(entries::getJSONObject).mapNotNull {
            Share.at(it.getString("address"), it.getString("user"), it.getString("password"))
        }
    } catch (_: GeneralSecurityException) {
        emptyList()
    } catch (_: JSONException) {
        emptyList()
    }
}
