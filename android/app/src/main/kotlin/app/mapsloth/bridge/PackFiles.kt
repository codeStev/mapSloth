package app.mapsloth.bridge

import java.io.IOException

/**
 * Asset packs the file system doesn't have, known by an address instead of
 * a path (ADR-0116). Read from any thread, several at once. What is gone,
 * or may no longer be read, is a `FileNotFoundException`.
 */
interface PackFiles {
    /**
     * What the library calls the file picked as [uri], and may read from
     * now on: its path if it has one, else its address.
     */
    @Throws(IOException::class)
    fun keep(uri: String): String

    /** The length in bytes of the file at [address]. */
    @Throws(IOException::class)
    fun size(address: String): Long

    /** [length] bytes of the file at [address] from [offset] on. */
    @Throws(IOException::class)
    fun read(address: String, offset: Long, length: Int): ByteArray
}
