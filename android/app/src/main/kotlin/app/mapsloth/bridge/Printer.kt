package app.mapsloth.bridge

import java.io.File

/** Hands a PDF to a printer (Android's print dialog, ADR-0097). */
fun interface Printer {
    /** Lets the user pick the printer for [pdf]. */
    fun print(pdf: File)
}
