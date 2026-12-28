package app.mapsloth.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.ImageBitmap
import app.mapsloth.bridge.Core
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * The thumbnail of the asset [hash], once it is decoded. Fetched and turned
 * into a bitmap off the main thread, and asked for again only while it is
 * missing: many thumbnails arriving one by one don't hold up the screen.
 */
@Composable
internal fun rememberThumbnail(core: Core, hash: String): State<ImageBitmap?> {
    val image = remember(core, hash) { mutableStateOf<ImageBitmap?>(null) }
    LaunchedEffect(image, core.thumbnails) {
        if (image.value == null) {
            image.value = withContext(Dispatchers.IO) { core.thumbnail(hash)?.bitmap() }
        }
    }
    return image
}
