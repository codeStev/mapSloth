package app.mapsloth.bridge

import java.io.File
import java.io.IOException

/**
 * Which packs an import takes: those picked with Android's file picker, or
 * else all in the shared [folder] (the index skips what it has already).
 */
class PackPicker(private val folder: File, private val files: PackFiles, private val import: () -> Unit) {
    /** The files picked for the import about to start. */
    private var picked: List<String>? = null

    /** What to tell the user after the last import was asked for, if anything. */
    var note: String? = null
        private set

    /** Imports the files the picker gave ([uris]; none: cancelled). */
    fun import(uris: List<String>) {
        if (uris.isEmpty()) return
        picked = uris
        import()
        picked = null
    }

    /** The packs to import, files with one of [extensions]. */
    fun answer(extensions: List<String>): List<String> {
        note = null
        val chosen = picked
        val found = chosen?.let(::kept) ?: folder.walkTopDown().filter { it.isFile }.map { it.path }.toList()
        val packs = found.filter { file -> extensions.any { file.endsWith(".$it", ignoreCase = true) } }
        if (packs.isEmpty() && note == null) {
            note = if (chosen == null) {
                "No packs in Documents/MapSloth yet: copy them there, or use Choose packs…"
            } else {
                "Those are no Dungeondraft packs (${extensions.joinToString { ".$it" }})."
            }
        }
        return packs
    }

    private fun kept(uris: List<String>): List<String> = uris.mapNotNull {
        try {
            files.keep(it)
        } catch (e: IOException) {
            note = "Couldn't read what was picked: ${e.message}"
            null
        }
    }
}
