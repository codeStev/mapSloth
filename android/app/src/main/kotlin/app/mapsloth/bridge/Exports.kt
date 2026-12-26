package app.mapsloth.bridge

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.setValue
import uniffi.mapsloth_android.ExportView
import uniffi.mapsloth_android.MapSloth
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.PackageView
import uniffi.mapsloth_session.PathRequest
import java.io.File

/**
 * Exporting the map to files: how, and where they go in the [shared]
 * folder. [send] gives the session an intent.
 */
class Exports internal constructor(
    private val session: MapSloth,
    shared: File,
    private val send: (Intent) -> Unit,
) {
    /** Where exports go, each into a folder of its own. */
    val folder = File(shared, "Exports")

    /** The resolution set last (an index into the dialog's), for sending to a VTT too. */
    var resolution by mutableIntStateOf(session.exportResolution().toInt())
        private set

    /** The image format of the last export (an index into the dialog's). */
    val images: Int get() = session.exportImages().toInt()

    /** The resolution set last in pixels per cell. */
    val ppc: UInt get() = ppc(resolution)

    /** The resolutions to choose from, in pixels per cell. */
    val resolutions: List<UInt> by lazy { session.exportView(0u, 1u).resolutions }

    /** What to call the export once the session asks where it goes. */
    private var name: String? = null

    /** The export dialog for [format] at the [resolution]th resolution. */
    fun view(format: Int, resolution: Int): ExportView = session.exportView(format.toUInt(), ppc(resolution))

    /** Exports and sends at the [index]th resolution from now on. */
    fun chooseResolution(index: Int) {
        session.setExportResolution(index.toUInt())
        resolution = index
    }

    /** What exporting all maps of the collection at the [resolution]th resolution writes; `null` without one. */
    fun all(resolution: Int): PackageView? = session.packageView(ppc(resolution))

    /** Exports all maps of the collection with the [images]th image format at the [resolution]th resolution. */
    fun startAll(images: Int, resolution: Int) {
        chooseResolution(resolution)
        session.setExportImages(images.toUInt())
        send(Intent.PackageCollection(images.toULong(), ppc))
    }

    /** Exports the map as [name] in [format] with the [images]th image format at the [resolution]th resolution. */
    fun start(format: Int, images: Int, resolution: Int, name: String) {
        chooseResolution(resolution)
        session.setExportImages(images.toUInt())
        this.name = name
        send(Intent.Export(format.toULong(), images.toULong(), ppc))
        this.name = null
    }

    /** Where the export the session asks about goes (`null`: none was started here). */
    internal fun path(request: PathRequest.Export): String? {
        val extension = request.filters.first().extensions.first()
        return name?.let { File(folder, "$it.$extension").path }
    }

    private fun ppc(resolution: Int): UInt = resolutions.getOrElse(resolution) { resolutions.first() }
}
