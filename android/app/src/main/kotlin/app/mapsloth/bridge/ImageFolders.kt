package app.mapsloth.bridge

import java.io.File

/** The images an asset folder may hold (as the asset library reads them). */
private val IMAGES = setOf("png", "webp", "jpg", "jpeg")

/** The images under [shared], by path; [without] (the exports) is left out. */
fun images(shared: File, without: File): List<File> = shared.walkTopDown()
    .onEnter { it != without }
    .filter { it.isFile && it.extension.lowercase() in IMAGES }
    .sortedBy { it.path }
    .toList()

/**
 * The folders under [shared] that hold images, themselves or further
 * down, by path; [without] (the exports) is left out.
 */
fun imageFolders(shared: File, without: File): List<File> = images(shared, without)
    .asSequence()
    .flatMap { image -> generateSequence(image.parentFile) { it.parentFile }.takeWhile { it != shared } }
    .distinct()
    .sortedBy { it.path }
    .toList()
