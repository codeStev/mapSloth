package app.mapsloth

import app.mapsloth.bridge.PackFiles
import java.io.File
import java.io.FileNotFoundException

/** No other apps to read packs from. */
object NoPackFiles : PackFiles {
    override fun keep(uri: String): String = throw FileNotFoundException(uri)

    override fun size(address: String): Long = throw FileNotFoundException(address)

    override fun read(address: String, offset: Long, length: Int): ByteArray = throw FileNotFoundException(address)

    override fun copy(uri: String, folder: File, most: Long): File = throw FileNotFoundException(uri)
}
