package app.mapsloth.bridge

import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File
import java.io.IOException

/** The largest file copied; a mod's code may have 64 MiB. */
private const val LARGEST = 80L shl 20

/**
 * Mods picked outside the shared folder (ADR-0135): with Android's file
 * picker, or on a network share. They are copied to [folder] through
 * [files] first; [install] then asks for the mods to install.
 */
class ModPicker(
    private val files: PackFiles,
    private val folder: File,
    private val install: () -> Unit,
    private val io: CoroutineDispatcher = Dispatchers.IO,
    private val say: (String) -> Unit,
) {
    /** The copies for the question about to come. */
    private var picked: List<String>? = null
    private var copies = 0

    init {
        // Those of the last run are installed by now.
        folder.deleteRecursively()
    }

    /** Installs the files the picker gave ([uris]; none: cancelled). */
    suspend fun pick(uris: List<String>) {
        if (uris.isEmpty()) return
        try {
            fetch(uris)
        } catch (e: IOException) {
            say("Couldn't read what was picked: ${e.message}")
        }
    }

    /** Copies the files at [addresses] here and installs them. */
    @Throws(IOException::class)
    suspend fun fetch(addresses: List<String>) {
        picked = withContext(io) { addresses.map(::copied) }
        install()
        picked = null
    }

    /** Each in a folder of its own: names may be the same. */
    private fun copied(address: String): String {
        val own = File(folder, "${copies++}").apply { mkdirs() }
        return files.copy(address, own, LARGEST).path
    }

    /** The files to install, if they were picked already; else the user is to be asked. */
    fun answer(): List<String>? = picked
}
