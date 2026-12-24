package app.mapsloth

import app.mapsloth.bridge.BuildSource
import app.mapsloth.bridge.Core
import app.mapsloth.bridge.Outputs
import app.mapsloth.bridge.Ports
import app.mapsloth.bridge.Printer
import app.mapsloth.bridge.Roots
import app.mapsloth.bridge.Sharer
import app.mapsloth.bridge.SoundPlayer
import java.io.File

/** A core with its files in [files] and maps in [folder], on a device that keeps nothing. */
fun testCore(
    files: File,
    folder: File,
    printer: Printer = Printer {},
    sharer: Sharer = Sharer {},
    builds: BuildSource = NoBuilds,
): Core {
    val outputs = Outputs(printer, sharer, SoundPlayer {})
    return Core(files, folder, Ports(MemoryVault(), Roots { emptyList() }, NoPackFiles, outputs, builds))
}
