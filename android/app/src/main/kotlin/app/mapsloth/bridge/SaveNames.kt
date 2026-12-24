package app.mapsloth.bridge

import java.io.File

/** Characters shared storage doesn't take in a file name. */
private const val FORBIDDEN = "\\/:*?\"<>|"

/** The longest file name in bytes (Android's file systems). */
private const val LONGEST = 255

/**
 * The file a map called [name] is saved to in [folder], with [extension];
 * `null` if a file can't have that name. An extension typed along counts
 * once.
 */
fun mapFile(folder: File, name: String, extension: String): File? {
    val stem = name.trim().removeSuffix(".$extension").trim()
    val bad = stem.isEmpty() || stem.startsWith('.') || stem.any { it in FORBIDDEN || it.isISOControl() }
    val file = "$stem.$extension"
    return if (bad || file.toByteArray().size > LONGEST) null else File(folder, file)
}

/**
 * A name like [suggested] (without extension) no map in [folder] has yet:
 * the name itself, else "name 2", "name 3" …
 */
fun freeName(folder: File, suggested: String, extension: String): String {
    val stem = suggested.removeSuffix(".$extension")
    return (sequenceOf(stem) + generateSequence(2) { it + 1 }.map { "$stem $it" })
        .first { !File(folder, "$it.$extension").exists() }
}
