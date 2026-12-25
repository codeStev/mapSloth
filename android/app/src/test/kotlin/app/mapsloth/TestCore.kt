package app.mapsloth

import app.mapsloth.bridge.BuildSource
import app.mapsloth.bridge.Core
import app.mapsloth.bridge.Outputs
import app.mapsloth.bridge.Ports
import app.mapsloth.bridge.Printer
import app.mapsloth.bridge.Roots
import app.mapsloth.bridge.ShareClient
import app.mapsloth.bridge.Sharer
import app.mapsloth.bridge.SoundPlayer
import java.io.File

/** Prints and shares with what is given, silently. */
fun testOutputs(
    printer: Printer = Printer { _, _ -> },
    sharer: Sharer = Sharer {}
) = Outputs(printer, sharer, SoundPlayer {})

/** A core with its files in [files] and maps in [folder], on a device that keeps nothing. */
fun testCore(
    files: File,
    folder: File,
    outputs: Outputs = testOutputs(),
    builds: BuildSource = NoBuilds,
    shares: ShareClient = NoShares,
): Core = Core(files, folder, Ports(MemoryVault(), Roots { emptyList() }, NoPackFiles, shares, outputs, builds))
