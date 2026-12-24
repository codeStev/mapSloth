package app.mapsloth.platform

import android.os.Environment
import java.io.File

/** `Documents/MapSloth`, where maps and packs live (ADR-0097). */
fun sharedFolder(): File = File(
    Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOCUMENTS),
    "MapSloth",
).apply { mkdirs() }
