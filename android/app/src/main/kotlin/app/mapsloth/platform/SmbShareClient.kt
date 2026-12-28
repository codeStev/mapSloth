package app.mapsloth.platform

import app.mapsloth.bridge.OfflineException
import app.mapsloth.bridge.Server
import app.mapsloth.bridge.ShareClient
import app.mapsloth.bridge.ShareEntry
import app.mapsloth.bridge.UnlistedException
import app.mapsloth.bridge.reason
import com.hierynomus.msdtyp.AccessMask
import com.hierynomus.mserref.NtStatus
import com.hierynomus.msfscc.FileAttributes
import com.hierynomus.mssmb2.SMB2CreateDisposition
import com.hierynomus.mssmb2.SMB2ImpersonationLevel
import com.hierynomus.mssmb2.SMB2ShareAccess
import com.hierynomus.mssmb2.SMBApiException
import com.hierynomus.protocol.commons.EnumWithValue.EnumUtils
import com.hierynomus.smbj.SMBClient
import com.hierynomus.smbj.SmbConfig
import com.hierynomus.smbj.auth.AuthenticationContext
import com.hierynomus.smbj.common.SMBRuntimeException
import com.hierynomus.smbj.session.Session
import com.hierynomus.smbj.share.DiskShare
import com.hierynomus.smbj.share.File
import com.hierynomus.smbj.share.NamedPipe
import com.hierynomus.smbj.share.PipeShare
import java.io.EOFException
import java.io.FileNotFoundException
import java.io.IOException
import java.util.concurrent.TimeUnit

/** How long a server may take to answer. */
private const val TIMEOUT_SECONDS = 10L

/** Folders deep a share is searched: links in it may go in circles. */
private const val DEPTH = 16

/** The share with the server's services. */
private const val SERVICES = "IPC$"

/** [pipe] as the share list reads it. */
private class PipeToService(private val pipe: NamedPipe) : ServicePipe {
    override fun write(message: ByteArray) {
        pipe.write(message)
    }

    override fun read(into: ByteArray): Int = pipe.read(into)
}

/** Network shares over SMB 2 and 3, through smbj (ADR-0117). */
class SmbShareClient : ShareClient {
    private val client by lazy {
        SMBClient(SmbConfig.builder().withTimeout(TIMEOUT_SECONDS, TimeUnit.SECONDS).build())
    }

    /** A connection to a share, and the files open in it. */
    private class Open(val disk: DiskShare) {
        val files = HashMap<String, File>()
    }

    /** The open shares by server, login and name. */
    private val open = HashMap<Pair<Server, String>, Open>()

    override fun list(server: Server, path: String): List<ShareEntry> {
        if (path.isEmpty()) return translated(server, path) { shares(server) }
        return asking(server, path) { entries(it.disk, path) }
    }

    override fun find(server: Server, path: String, extensions: List<String>): List<String> = asking(server, path) {
        val found = mutableListOf<String>()
        search(it.disk, path, DEPTH) { file ->
            if (extensions.any { file.endsWith(it, ignoreCase = true) }) found += file
        }
        found.sorted()
    }

    private fun shares(server: Server): List<ShareEntry> {
        val session = session(server)
        try {
            (session.connectShare(SERVICES) as PipeShare).use { services ->
                services.open(
                    SERVER_SERVICE,
                    SMB2ImpersonationLevel.Impersonation,
                    setOf(AccessMask.GENERIC_READ, AccessMask.GENERIC_WRITE),
                    null,
                    SMB2ShareAccess.ALL,
                    SMB2CreateDisposition.FILE_OPEN,
                    null,
                ).use { pipe ->
                    return shareNames(PipeToService(pipe)).map { ShareEntry(it, it, folder = true) }
                }
            }
        } catch (e: SMBApiException) {
            throw unlisted(server, e)
        } catch (e: ServiceException) {
            throw unlisted(server, e)
        } finally {
            session.close()
        }
    }

    private fun unlisted(server: Server, cause: Exception) = UnlistedException(
        "${server.host} doesn't tell its shares: add the share's name to the server, like ${server.host}/packs",
        cause,
    )

    private fun entries(disk: DiskShare, path: String): List<ShareEntry> =
        disk.list(inShare(path)).filter { it.fileName != "." && it.fileName != ".." }.map {
            val folder = EnumUtils.isSet(it.fileAttributes, FileAttributes.FILE_ATTRIBUTE_DIRECTORY)
            ShareEntry(it.fileName, "$path/${it.fileName}", folder)
        }

    private fun search(disk: DiskShare, path: String, depth: Int, found: (String) -> Unit) {
        for (entry in entries(disk, path)) {
            when {
                !entry.folder -> found(entry.path)
                depth > 0 -> searchInner(disk, entry.path, depth - 1, found)
            }
        }
    }

    /** Like [search], but a folder the user may not see (a recycle bin, say) is left out. */
    private fun searchInner(disk: DiskShare, path: String, depth: Int, found: (String) -> Unit) = try {
        search(disk, path, depth, found)
    } catch (e: SMBApiException) {
        if (e.status != NtStatus.STATUS_ACCESS_DENIED) throw e
        Unit
    }

    /** [path] without the share, as the server writes it. */
    private fun inShare(path: String) = path.substringAfter('/', "").replace('/', '\\')

    override fun size(server: Server, path: String): Long = asking(server, path) { file(it, path).length }

    override fun read(server: Server, path: String, offset: Long, length: Int): ByteArray = asking(server, path) {
        val file = file(it, path)
        val bytes = ByteArray(length)
        var done = 0
        while (done < length) {
            val count = file.read(bytes, offset + done, done, length - done)
            if (count <= 0) throw EOFException("the file is too short")
            done += count
        }
        bytes
    }

    private fun file(connection: Open, path: String): File = synchronized(connection) {
        connection.files.getOrPut(path) {
            connection.disk.openFile(
                inShare(path),
                setOf(AccessMask.GENERIC_READ),
                null,
                // Others may still move or replace the pack.
                SMB2ShareAccess.ALL,
                SMB2CreateDisposition.FILE_OPEN,
                null,
            )
        }
    }

    /** Runs [ask]; once more on a new connection if the old one broke (server restarted, tablet asleep). */
    private fun <T> asking(server: Server, path: String, ask: (Open) -> T): T = translated(server, path) {
        val share = server to path.substringBefore('/')
        val known = synchronized(open) { open[share] }
        if (known == null) {
            fresh(share, ask)
        } else {
            try {
                ask(known)
            } catch (e: SMBApiException) {
                // An answer: only a closed session or file is worth another try.
                if (e.status in FINAL) throw e
                drop(share, known)
                fresh(share, ask)
            } catch (_: SMBRuntimeException) {
                drop(share, known)
                fresh(share, ask)
            }
        }
    }

    private fun <T> fresh(share: Pair<Server, String>, ask: (Open) -> T): T {
        val connection = connected(share)
        try {
            return ask(connection)
        } catch (e: SMBApiException) {
            throw e
        } catch (e: SMBRuntimeException) {
            drop(share, connection)
            throw e
        }
    }

    /** Gives up [broken]; another thread may have a new connection already. */
    private fun drop(share: Pair<Server, String>, broken: Open) {
        synchronized(open) { open.remove(share, broken) }
        try {
            // By force: the client would go on using it as long as it seems open.
            broken.disk.treeConnect.session.connection.close(true)
        } catch (_: IOException) {
            // It is gone either way.
        }
    }

    /** The share, connected to if it isn't. */
    private fun connected(share: Pair<Server, String>): Open = synchronized(open) {
        open.getOrPut(share) {
            val (server, name) = share
            val disk = session(server).connectShare(name) as? DiskShare
            Open(disk ?: throw IOException("$name is no share with files"))
        }
    }

    /** Logs in to [server]. */
    private fun session(server: Server): Session {
        val port = server.host.substringAfter(':', "").toIntOrNull() ?: SMBClient.DEFAULT_PORT
        val login = if (server.user.isEmpty()) {
            AuthenticationContext.guest()
        } else {
            val domain = server.user.substringBefore('\\', "")
            AuthenticationContext(server.user.substringAfter('\\'), server.password.toCharArray(), domain)
        }
        return client.connect(server.host.substringBefore(':'), port).authenticate(login)
    }

    /** What went wrong, in the app's words. */
    private fun <T> translated(server: Server, path: String, ask: () -> T): T = try {
        ask()
    } catch (e: SMBApiException) {
        throw when (e.status) {
            in MISSING -> FileNotFoundException("it is no longer on ${server.host}").initCause(e)
            in REFUSED -> IOException("${server.host} doesn't accept this user and password", e)
            NtStatus.STATUS_BAD_NETWORK_NAME ->
                IOException("${server.host} has no share ${path.substringBefore('/')}", e)
            else -> IOException("${server.host} answered ${e.status}", e)
        }
    } catch (e: SMBRuntimeException) {
        throw OfflineException("${server.host} can't be reached", e)
    } catch (e: EOFException) {
        throw e
    } catch (e: UnlistedException) {
        throw e
    } catch (e: IOException) {
        throw OfflineException("${server.host} can't be reached: ${e.reason()}", e)
    }

    private companion object {
        val MISSING = setOf(
            NtStatus.STATUS_OBJECT_NAME_NOT_FOUND,
            NtStatus.STATUS_OBJECT_PATH_NOT_FOUND,
            NtStatus.STATUS_NO_SUCH_FILE,
        )
        val REFUSED = setOf(
            NtStatus.STATUS_LOGON_FAILURE,
            NtStatus.STATUS_ACCESS_DENIED,
            NtStatus.STATUS_PASSWORD_EXPIRED,
        )

        /** Asking again on a new connection changes nothing. */
        val FINAL = MISSING + REFUSED + NtStatus.STATUS_BAD_NETWORK_NAME
    }
}
