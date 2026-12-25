package app.mapsloth.platform

import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Environment
import android.os.ParcelFileDescriptor
import android.os.ParcelFileDescriptor.AutoCloseInputStream
import android.provider.DocumentsContract
import android.provider.OpenableColumns
import android.util.LruCache
import androidx.core.net.toUri
import app.mapsloth.bridge.PackFiles
import java.io.EOFException
import java.io.File
import java.io.FileNotFoundException
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.nio.ByteBuffer

/** Android's provider for the tablet's storage and SD cards. */
private const val STORAGE = "com.android.externalstorage.documents"

/** Between a document's address and its name, which shows in the app. */
private const val NAME = "#/"

/** Packs kept open: opening one asks another app, reading doesn't. */
private const val OPEN_FILES = 8

/** How much is copied at once, in bytes. */
private const val BLOCK = 64 * 1024

/** What Android's file picker gives, through the apps that provide it. */
class ContentPackFiles(private val context: Context) : PackFiles {
    private val resolver: ContentResolver = context.contentResolver

    /** Reads at positions, so any number of threads share it; closed once nobody holds it. */
    private val open = LruCache<String, AutoCloseInputStream>(OPEN_FILES)

    override fun keep(uri: String): String {
        val document = uri.toUri()
        path(document)?.let { return it.path }
        try {
            resolver.takePersistableUriPermission(document, Intent.FLAG_GRANT_READ_URI_PERMISSION)
        } catch (e: SecurityException) {
            throw IOException("the app it comes from allows it only once", e)
        }
        return "$uri$NAME${name(document)}"
    }

    /** The file on the tablet or its SD card, read directly: all files access covers it (ADR-0097). */
    private fun path(document: Uri): File? {
        if (document.authority != STORAGE || !DocumentsContract.isDocumentUri(context, document)) return null
        val (volume, path) = DocumentsContract.getDocumentId(document).split(":", limit = 2)
            .takeIf { it.size == 2 } ?: return null
        val root = if (volume == "primary") Environment.getExternalStorageDirectory() else File("/storage", volume)
        return File(root, path).takeIf { it.canRead() }
    }

    private fun name(document: Uri): String {
        val name = resolver.query(document, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
            if (it.moveToFirst()) it.getString(0) else null
        }
        return (name ?: document.lastPathSegment.orEmpty()).replace('/', '_')
    }

    override fun size(address: String): Long = channel(address).size()

    override fun read(address: String, offset: Long, length: Int): ByteArray {
        val bytes = ByteBuffer.allocate(length)
        val channel = channel(address)
        while (bytes.hasRemaining()) {
            if (channel.read(bytes, offset + bytes.position()) < 0) throw EOFException("the file is too short")
        }
        return bytes.array()
    }

    /** As a stream: what a cloud drive only streams, or allows only once, is enough for a copy. */
    override fun copy(uri: String, folder: File, most: Long): File {
        val document = uri.toUri()
        val copy = File(folder, name(document))
        try {
            val from = resolver.openInputStream(document)
                ?: throw FileNotFoundException("the app it comes from is gone")
            from.use { copy.outputStream().use { to -> copy(from, to, most) } }
        } catch (e: SecurityException) {
            throw IOException("MapSloth may not read it", e)
        }
        return copy
    }

    private fun copy(from: InputStream, to: OutputStream, most: Long) {
        val block = ByteArray(BLOCK)
        var copied = 0L
        while (true) {
            val read = from.read(block)
            if (read < 0) return
            copied += read
            if (copied > most) throw IOException("the file is too large")
            to.write(block, 0, read)
        }
    }

    private fun channel(address: String) = synchronized(open) {
        open[address] ?: AutoCloseInputStream(descriptor(address)).also { open.put(address, it) }
    }.channel

    private fun descriptor(address: String): ParcelFileDescriptor = try {
        resolver.openFileDescriptor(address.substringBeforeLast(NAME).toUri(), "r")
    } catch (e: SecurityException) {
        throw FileNotFoundException("MapSloth may no longer read it").initCause(e)
    } ?: throw FileNotFoundException("the app it comes from is gone")
}
