package app.mapsloth.bridge

import java.io.File

/** Pack files on network [shares], and everything else through [apps]. */
internal class AllPackFiles(private val shares: NetworkShares, private val apps: PackFiles) : PackFiles {
    private fun of(address: String): PackFiles = if (address.startsWith(SMB)) shares else apps

    override fun keep(uri: String): String = of(uri).keep(uri)

    override fun size(address: String): Long = of(address).size(address)

    override fun read(address: String, offset: Long, length: Int): ByteArray = of(address).read(address, offset, length)

    override fun copy(uri: String, folder: File, most: Long): File = of(uri).copy(uri, folder, most)
}
