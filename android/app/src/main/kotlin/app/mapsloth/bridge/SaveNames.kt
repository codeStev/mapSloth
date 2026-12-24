package app.mapsloth.bridge

import java.io.File

/** Characters shared storage doesn't take in a file name. */
private const val FORBIDDEN = "\\/:*?\"<>|"

/** The longest file name in bytes (Android's file systems). */
private const val LONGEST = 255

/** The longest name that leaves room for a level's name and an extension. */
private const val LONGEST_STEM = 180

/**
 * The file a map called [name] is saved to in [folder], with [extension];
 * `null` if a file can't have that name. An extension typed along counts
 * once.
 */
fun mapFile(folder: File, name: String, extension: String): File? {
    val stem = name.trim().removeSuffix(".$extension").trim()
    val file = "$stem.$extension"
    return if (isFileName(stem) && file.toByteArray().size <= LONGEST) File(folder, file) else null
}

/**
 * Whether a file, and those named after it (an export's images), can be
 * called [name].
 */
fun isFileName(name: String): Boolean {
    val stem = name.trim()
    val bad = stem.isEmpty() || stem.startsWith('.') || stem.any { it in FORBIDDEN || it.isISOControl() }
    return !bad && stem.toByteArray().size <= LONGEST_STEM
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
