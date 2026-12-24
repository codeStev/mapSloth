package app.mapsloth.bridge

import java.io.IOException

/** How a share's address starts. */
internal const val SMB = "smb://"

/** A folder on a network share, and the login for it (ADR-0117). */
class Share(
    /** The server, with `:port` unless it is SMB's own. */
    val server: String,
    /** The share's name. */
    val name: String,
    /** The folder in it with the packs, "" for all of it. */
    val folder: String,
    /** The user, also as `DOMAIN\user`; "" for a guest. */
    val user: String,
    val password: String,
) {
    /** Where it is; files in it have addresses that go on from here. */
    val address: String = listOf(SMB + server, name, folder).filter { it.isNotEmpty() }.joinToString("/")

    companion object {
        /** The share at [address], `server/share/folder` with either slash and with or without `smb:`. */
        fun at(address: String, user: String, password: String): Share? {
            val parts = address.trim().replace('\\', '/').removePrefix("smb:").split('/').filter { it.isNotBlank() }
            if (parts.size < 2) return null
            return Share(parts[0], parts[1], parts.drop(2).joinToString("/"), user.trim(), password)
        }
    }
}

/** The server can't be reached. */
class OfflineException(message: String, cause: Throwable? = null) : IOException(message, cause)

/** Talks to network shares. Called from any thread, several at once. */
interface ShareClient {
    /** The addresses of the files in [share] whose name ends in [extension], in subfolders too. */
    @Throws(IOException::class)
    fun list(share: Share, extension: String): List<String>

    /** The length in bytes of the file at [address] in [share]. */
    @Throws(IOException::class)
    fun size(share: Share, address: String): Long

    /** [length] bytes of the file at [address] in [share] from [offset] on. */
    @Throws(IOException::class)
    fun read(share: Share, address: String, offset: Long, length: Int): ByteArray
}
