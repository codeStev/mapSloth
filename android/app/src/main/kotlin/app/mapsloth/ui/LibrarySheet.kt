package app.mapsloth.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SheetValue
import androidx.compose.material3.Text
import androidx.compose.material3.rememberBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.graphics.createBitmap
import app.mapsloth.bridge.Core
import uniffi.mapsloth_session.AssetSummary
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.Pixels
import java.nio.ByteBuffer

/**
 * The library as a bottom sheet (the design's "Tablet · Library sheet"):
 * search, "For this tool", "Recent", the assets found with thumbnails, and
 * importing the packs in `Documents/MapSloth`. A tap picks an asset (the
 * session switches to the tool that uses it, ADR-0055) and closes the sheet.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun LibrarySheet(core: Core, onClose: () -> Unit) {
    val state = rememberBottomSheetState(SheetValue.Hidden, setOf(SheetValue.Hidden, SheetValue.Expanded))
    LaunchedEffect(Unit) {
        core.libraryOpen = true
        // A first search shows what the library holds.
        core.send(Intent.SearchAssets(""))
    }
    val close = {
        core.libraryOpen = false
        onClose()
    }
    ModalBottomSheet(onDismissRequest = close, sheetState = state, modifier = Modifier.testTag("library-sheet")) {
        val library = core.library
        var text by remember { mutableStateOf("") }
        Column(Modifier.fillMaxWidth().height(560.dp).padding(horizontal = 24.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                Text("Assets", style = MaterialTheme.typography.titleMedium)
                OutlinedTextField(
                    value = text,
                    onValueChange = {
                        text = it
                        core.send(Intent.SearchAssets(it))
                    },
                    placeholder = { Text("Search the library") },
                    singleLine = true,
                    shape = RoundedCornerShape(24.dp),
                    modifier = Modifier.weight(1f).testTag("library-search"),
                )
            }
            Row(
                Modifier.padding(vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                val tool = core.activeTool?.assetCategory.orEmpty()
                FilterChip(
                    selected = library?.forTool == true,
                    onClick = { core.send(Intent.LibraryForTool(library?.forTool != true)) },
                    label = { Text(if (tool.isEmpty()) "For this tool" else "For this tool: $tool") },
                    modifier = Modifier.testTag("library-for-tool"),
                )
                FilterChip(
                    selected = library?.recent == true,
                    onClick = { core.send(Intent.LibraryRecent(library?.recent != true)) },
                    label = { Text("Recent") },
                    modifier = Modifier.testTag("library-recent"),
                )
                OutlinedButton(onClick = { core.send(Intent.ImportPacks) }, Modifier.testTag("import-packs")) {
                    Text("Import packs")
                }
                Spacer(Modifier.weight(1f))
                val count = library?.assets?.size ?: 0
                val filters = library?.filters.orEmpty()
                Text(
                    (if (count == 1) "1 asset" else "$count assets") + if (filters.isEmpty()) "" else " · $filters",
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    style = MaterialTheme.typography.bodySmall,
                )
            }
            // The palette, as in the desktop's library dock: colour for new
            // colourable objects (or what the hint says).
            PaletteRow(
                core.palette,
                current = core.color,
                hint = core.paletteHint,
                tag = "palette",
                onPick = { core.send(Intent.PickColor(it)) },
                modifier = Modifier.padding(bottom = 12.dp),
            )
            val assets = library?.assets.orEmpty()
            if (assets.isEmpty()) {
                Text(
                    "Nothing found. Copy asset packs into Documents/MapSloth and tap Import packs.",
                    Modifier.padding(top = 24.dp),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            LazyVerticalGrid(
                GridCells.Adaptive(104.dp),
                Modifier.fillMaxSize().testTag("library-grid"),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                items(assets, key = { it.hash }) { asset ->
                    AssetTile(core, asset, picked = asset.hash == library?.picked) {
                        core.send(Intent.PickAsset(asset.hash))
                        close()
                    }
                }
            }
        }
    }
}

@Composable
private fun AssetTile(core: Core, asset: AssetSummary, picked: Boolean, onPick: () -> Unit) {
    // Asked again when thumbnails arrive (decoded in the background).
    val image: ImageBitmap? = remember(asset.hash, core.thumbnails) { core.thumbnail(asset.hash)?.bitmap() }
    val accent = MaterialTheme.colorScheme.tertiary
    Column(
        Modifier.clip(RoundedCornerShape(12.dp))
            .background(if (picked) accent.copy(alpha = 0.12f) else MaterialTheme.colorScheme.surfaceVariant)
            .border(
                if (picked) 2.dp else 1.dp,
                if (picked) accent else MaterialTheme.colorScheme.outlineVariant,
                RoundedCornerShape(12.dp)
            )
            .clickable(onClick = onPick)
            .testTag("asset:${asset.hash}")
            .padding(8.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Box(Modifier.fillMaxWidth().aspectRatio(1.25f), contentAlignment = Alignment.Center) {
            if (image != null) {
                Image(
                    image,
                    contentDescription = asset.name,
                    contentScale = ContentScale.Fit,
                    modifier = Modifier.fillMaxSize()
                )
            }
        }
        Text(asset.name, style = MaterialTheme.typography.labelMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** The pixels as a bitmap (RGBA, as Android's ARGB_8888 keeps them). */
fun Pixels.bitmap(): ImageBitmap {
    val w = width.toInt().coerceAtLeast(1)
    val h = height.toInt().coerceAtLeast(1)
    return createBitmap(w, h).apply {
        copyPixelsFromBuffer(ByteBuffer.wrap(rgba))
    }.asImageBitmap()
}
