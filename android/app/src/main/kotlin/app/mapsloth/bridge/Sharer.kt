package app.mapsloth.bridge

import java.io.File

/** Hands files to other apps (Android's share sheet, ADR-0097). */
fun interface Sharer {
    /** Lets the user pick what to do with [files]. */
    fun share(files: List<File>)
}
