package app.mapsloth.ui

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import app.mapsloth.bridge.Core
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.mapsloth_android.StampsView
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.Stamp

/** The library's Stamps tab (ADR-0034): a tap picks a stamp for the Stamp tool. */
@Composable
fun StampBrowser(core: Core, close: () -> Unit) {
    LaunchedEffect(Unit) { core.send(Intent.RefreshStamps) }
    val stamps = core.stamps
    val search = @Composable { modifier: Modifier ->
        SearchField("Search stamps", "stamp-search", modifier) { core.send(Intent.SearchStamps(it)) }
    }
    if (lowScreen()) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            LibraryTabs(core)
            search(Modifier.weight(1f))
            TextButton(close, Modifier.testTag("library-close")) { Text("Close") }
        }
        Row(
            Modifier.horizontalScroll(rememberScrollState()),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            LibraryPalette(core)
            StampTool(core, stamps, close)
        }
    } else {
        search(Modifier)
        Row(
            Modifier.padding(vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) { StampTool(core, stamps, close) }
        LibraryPalette(core)
    }
    LazyVerticalGrid(
        GridCells.Adaptive(128.dp),
        Modifier.fillMaxSize().testTag("stamp-grid"),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        items(stamps?.shown.orEmpty(), key = { it.key }) { stamp ->
            StampTile(core, stamp, picked = stamp.key == stamps?.picked) {
                core.send(Intent.PickPrefab(stamp.key))
                close()
            }
        }
    }
}

/** The way to the Stamp tool, and how many stamps there are. */
@Composable
private fun StampTool(core: Core, stamps: StampsView?, close: () -> Unit) {
    OutlinedButton({
        core.send(Intent.OpenPrefabTool)
        close()
    }, Modifier.testTag("stamp-tool")) { Text("Stamp tool") }
    Text(
        stamps?.let(::about).orEmpty(),
        Modifier.testTag("stamp-count"),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        style = MaterialTheme.typography.bodySmall,
    )
}

/** How many stamps there are, or how to make the first. */
private fun about(stamps: StampsView): String {
    val shown = stamps.shown.size
    val total = stamps.total.toInt()
    return when {
        total == 0 ->
            "No stamps yet. Select objects (and a light) with the Select tool, " +
                "then save them as a stamp in its inspector."
        shown < total -> "$shown of $total stamps"
        total == 1 -> "1 stamp"
        else -> "$total stamps"
    }
}

@Composable
private fun StampTile(core: Core, stamp: Stamp, picked: Boolean, onPick: () -> Unit) {
    val image by produceState<ImageBitmap?>(null, stamp) {
        value = withContext(Dispatchers.IO) { core.stampThumbnail(stamp.key)?.bitmap() }
    }
    LibraryTile("stamp:${stamp.name}", stamp.name, image, picked = picked, about = stamp.contents, onPick = onPick)
}
