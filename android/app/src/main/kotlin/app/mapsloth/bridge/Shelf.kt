package app.mapsloth.bridge

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import uniffi.mapsloth_android.AssetFile
import uniffi.mapsloth_android.MapSloth

/** The settings' keys, the desktop's too. */
private const val TAB = "libraryTab"
private const val STAMPS = "stamps"
private const val ASSETS = "assets"
private const val SIZE = "thumbnailSize"

/** The least width of the library's thumbnails, in dp, unless set otherwise. */
private const val USUAL_SIZE = 104f

/** How the library shows what it has (kept with the settings), and where assets are stored. */
class Shelf internal constructor(private val session: MapSloth) {
    private var stamps by mutableStateOf(session.layoutValue(TAB) == STAMPS)
    private var size by mutableFloatStateOf(
        (session.layoutValue(SIZE)?.toFloatOrNull() ?: USUAL_SIZE).coerceIn(SIZES),
    )

    /** The sheet shows its Stamps tab. */
    var stampsTab: Boolean
        get() = stamps
        set(value) {
            stamps = value
            session.setLayoutValue(TAB, if (value) STAMPS else ASSETS)
        }

    /** The least width of the thumbnails, in dp. */
    var thumbnailSize: Float
        get() = size
        set(value) {
            size = value.coerceIn(SIZES)
            session.setLayoutValue(SIZE, size.toInt().toString())
        }

    /** Nothing was imported yet. */
    val empty: Boolean get() = session.libraryEmpty()

    /** Where the asset is stored (ADR-0095). */
    fun files(hash: String): List<AssetFile> = session.assetFiles(hash)

    companion object {
        /** The widths [thumbnailSize] can have. */
        val SIZES = 72f..160f
    }
}
