package app.mapsloth.bridge

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import androidx.core.graphics.createBitmap
import uniffi.mapsloth_session.MapCard
import uniffi.mapsloth_session.Pixels
import java.io.File
import java.nio.ByteBuffer

/** A PNG's quality doesn't matter: it keeps every pixel. */
private const val LOSSLESS = 100

/**
 * The start screen's pictures of the maps: each drawn once by [draw] and
 * kept in [folder] until its map is written again.
 */
class MapPictures(private val folder: File, private val draw: (String) -> Pixels?) {
    /** The picture of [card]'s map (`null`: it can't be drawn). Not on the main thread. */
    fun of(card: MapCard): Bitmap? {
        val map = Integer.toHexString(card.path.hashCode())
        val kept = File(folder, "$map-${card.modified}.png")
        if (kept.exists()) return BitmapFactory.decodeFile(kept.path)
        val picture = draw(card.path)?.let(::bitmap) ?: return null
        folder.mkdirs()
        folder.listFiles { file -> file.name.startsWith("$map-") }?.forEach { it.delete() }
        kept.outputStream().use { picture.compress(Bitmap.CompressFormat.PNG, LOSSLESS, it) }
        return picture
    }

    /** Forgets them all: they are drawn again (assets became known). */
    fun clear() {
        folder.deleteRecursively()
    }

    private fun bitmap(pixels: Pixels): Bitmap =
        createBitmap(pixels.width.toInt(), pixels.height.toInt()).apply {
            copyPixelsFromBuffer(ByteBuffer.wrap(pixels.rgba))
        }
}
