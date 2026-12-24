package app.mapsloth.platform

import app.mapsloth.bridge.OfflineException
import app.mapsloth.bridge.Share
import app.mapsloth.bridge.ShareClient
import com.hierynomus.msdtyp.AccessMask
import com.hierynomus.mserref.NtStatus
import com.hierynomus.msfscc.FileAttributes
import com.hierynomus.mssmb2.SMB2CreateDisposition
import com.hierynomus.mssmb2.SMB2ShareAccess
import com.hierynomus.mssmb2.SMBApiException
import com.hierynomus.protocol.commons.EnumWithValue.EnumUtils
import com.hierynomus.smbj.SMBClient
import com.hierynomus.smbj.SmbConfig
import com.hierynomus.smbj.auth.AuthenticationContext
import com.hierynomus.smbj.common.SMBRuntimeException
import com.hierynomus.smbj.share.DiskShare
import com.hierynomus.smbj.share.File
import java.io.EOFException
import java.io.FileNotFoundException
import java.io.IOException
import java.util.concurrent.TimeUnit

/** How long a server may take to answer. */
private const val TIMEOUT_SECONDS = 10L

/** Folders deep a share is searched: links in it may go in circles. */
private const val DEPTH = 16

/** Network shares over SMB 2 and 3, through smbj (ADR-0117). */
class SmbShareClient : ShareClient {
    private val client by lazy {
        SMBClient(SmbConfig.builder().withTimeout(TIMEOUT_SECONDS, TimeUnit.SECONDS).build())
    }

    /** A connection to a share, and the files open in it. */
    private class Open(val disk: DiskShare) {
        val files = HashMap<String, File>()
    }

    /** The open shares by address and login. */
    private val open = HashMap<List<String>, Open>()

    override fun list(share: Share, extension: String): List<String> = asking(share) { connection ->
        val found = mutableListOf<String>()
        search(connection.disk, share.folder, DEPTH) { path ->
            if (path.endsWith(extension, ignoreCase = true)) found += "${root(share)}/$path"
        }
        found.sorted()
    }

    private fun search(disk: DiskShare, folder: String, depth: Int, found: (String) -> Unit) {
        for (entry in disk.list(folder.replace('/', '\\'))) {
            val name = entry.fileName
            if (name == "." || name == "..") continue
            val path = if (folder.isEmpty()) name else "$folder/$name"
            val isFolder = EnumUtils.isSet(entry.fileAttributes, FileAttributes.FILE_ATTRIBUTE_DIRECTORY)
            when {
                !isFolder -> found(path)
                depth > 0 -> searchInner(disk, path, depth - 1, found)
            }
        }
    }

    /** Like [search], but a folder the user may not see (a recycle bin, say) is left out. */
    private fun searchInner(disk: DiskShare, folder: String, depth: Int, found: (String) -> Unit) = try {
        search(disk, folder, depth, found)
    } catch (e: SMBApiException) {
        if (e.status != NtStatus.STATUS_ACCESS_DENIED) throw e
        Unit
    }

    override fun size(share: Share, address: String): Long = asking(share) { file(it, share, address).length }

    override fun read(share: Share, address: String, offset: Long, length: Int): ByteArray = asking(share) {
        val file = file(it, share, address)
        val bytes = ByteArray(length)
        var done = 0
        while (done < length) {
            val count = file.read(bytes, offset + done, done, length - done)
            if (count <= 0) throw EOFException("the file is too short")
            done += count
        }
        bytes
    }

    /** The share itself, without the folder in it. */
    private fun root(share: Share) = share.address.removeSuffix(share.folder).removeSuffix("/")

    private fun file(connection: Open, share: Share, address: String): File = synchronized(connection) {
        connection.files.getOrPut(address) {
            connection.disk.openFile(
                address.removePrefix("${root(share)}/").replace('/', '\\'),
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
    private fun <T> asking(share: Share, ask: (Open) -> T): T = translated(share) {
        val known = synchronized(open) { open[key(share)] }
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

    private fun <T> fresh(share: Share, ask: (Open) -> T): T {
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

    private fun key(share: Share) = listOf(share.server, share.name, share.user, share.password)

    /** Gives up [broken]; another thread may have a new connection already. */
    private fun drop(share: Share, broken: Open) {
        synchronized(open) { open.remove(key(share), broken) }
        try {
            // By force: the client would go on using it as long as it seems open.
            broken.disk.treeConnect.session.connection.close(true)
        } catch (_: IOException) {
            // It is gone either way.
        }
    }

    /** The share, connected to if it isn't. */
    private fun connected(share: Share): Open = synchronized(open) {
        open.getOrPut(key(share)) {
            val port = share.server.substringAfter(':', "").toIntOrNull() ?: SMBClient.DEFAULT_PORT
            val connection = client.connect(share.server.substringBefore(':'), port)
            val login = if (share.user.isEmpty()) {
                AuthenticationContext.guest()
            } else {
                val domain = share.user.substringBefore('\\', "")
                AuthenticationContext(share.user.substringAfter('\\'), share.password.toCharArray(), domain)
            }
            val disk = connection.authenticate(login).connectShare(share.name) as? DiskShare
            Open(disk ?: throw IOException("${share.name} is no share with files"))
        }
    }

    /** What went wrong, in the app's words. */
    private fun <T> translated(share: Share, ask: () -> T): T = try {
        ask()
    } catch (e: SMBApiException) {
        throw when (e.status) {
            in MISSING -> FileNotFoundException("it is no longer on ${share.server}").initCause(e)
            in REFUSED -> IOException("${share.server} doesn't accept this user and password", e)
            NtStatus.STATUS_BAD_NETWORK_NAME -> IOException("${share.server} has no share ${share.name}", e)
            else -> IOException("${share.server} answered ${e.status}", e)
        }
    } catch (e: SMBRuntimeException) {
        throw OfflineException("${share.server} can't be reached", e)
    } catch (e: EOFException) {
        throw e
    } catch (e: IOException) {
        throw OfflineException("${share.server} can't be reached: ${e.message}", e)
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
