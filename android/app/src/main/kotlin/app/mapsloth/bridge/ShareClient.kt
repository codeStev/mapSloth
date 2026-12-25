package app.mapsloth.bridge

import java.io.IOException

/** How the address of a file on a network share starts. */
internal const val SMB = "smb://"

/** How the names of packs end: Dungeondraft's, and MapSloth's own (ADR-0131). */
internal val PACKS = listOf(".dungeondraft_pack", ".slothpack")

/** Whether [name] is one of a pack. */
internal fun isPack(name: String): Boolean = PACKS.any { name.endsWith(it, ignoreCase = true) }

/** A server with network shares, and the login for it (ADR-0117). */
data class Server(
    /** Its name or IP address, with `:port` unless it is SMB's own. */
    val host: String,
    /** The user, also as `DOMAIN\user`; "" for a guest. */
    val user: String,
    val password: String,
) {
    /** Where [path] (share, then folders) is; files in it have addresses that go on from here. */
    fun address(path: String): String = "$SMB$host/$path"

    /** The path [address] names on this server; `null` if it is on another. */
    fun path(address: String): String? = address.removePrefix("$SMB$host/").takeIf { it != address }

    // The password stays out of logs.
    override fun toString(): String = "$SMB$host"
}

/** What lies in a folder of a server: another folder (or share), or a file. */
data class ShareEntry(val name: String, val path: String, val folder: Boolean) {
    /** Whether it can be imported by itself. */
    val pack: Boolean = !folder && isPack(name)
}

/** The server can't be reached. */
class OfflineException(message: String, cause: Throwable? = null) : IOException(message, cause)

/** The server doesn't tell its shares: they have to be named. */
class UnlistedException(message: String, cause: Throwable? = null) : IOException(message, cause)

/**
 * Talks to servers with network shares. Paths start with the share and
 * use `/`. Called from any thread, several at once.
 */
interface ShareClient {
    /** What is at [path]; at "" the server's shares. */
    @Throws(IOException::class)
    fun list(server: Server, path: String): List<ShareEntry>

    /** The paths of the files at [path] whose name ends in one of [extensions], in subfolders too. */
    @Throws(IOException::class)
    fun find(server: Server, path: String, extensions: List<String>): List<String>

    /** The length in bytes of the file at [path]. */
    @Throws(IOException::class)
    fun size(server: Server, path: String): Long

    /** [length] bytes of the file at [path] from [offset] on. */
    @Throws(IOException::class)
    fun read(server: Server, path: String, offset: Long, length: Int): ByteArray
}
