package app.mapsloth.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SheetValue
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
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
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.core.graphics.createBitmap
import app.mapsloth.bridge.Core
import app.mapsloth.bridge.Shelf
import app.mapsloth.bridge.Sought
import uniffi.mapsloth_android.LibraryView
import uniffi.mapsloth_session.AssetSummary
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.PanelEvent
import uniffi.mapsloth_session.Pixels
import java.nio.ByteBuffer

/**
 * The library over the map (the design's "Tablet · Library sheet"; on a
 * phone it has the whole screen, ADR-0130): the Assets tab with search,
 * filters, thumbnails and importing, and the Stamps tab. A tap picks an
 * asset or a stamp (the session switches to the tool that uses it,
 * ADR-0055) and closes the library.
 */
@Composable
fun LibrarySheet(core: Core, onClose: () -> Unit) {
    LaunchedEffect(Unit) {
        core.libraryOpen = true
    }
    val close = {
        core.libraryOpen = false
        core.importSeen()
        onClose()
    }
    // For a panel's slot, only assets will do.
    val stamps = core.slot == null && core.shelf.stampsTab
    if (lowScreen()) {
        RoomyWindow(close, Modifier.testTag("library-sheet")) {
            core.importing?.let { ImportProgress(it) }
            if (stamps) StampBrowser(core, close) else LowAssetBrowser(core, close)
        }
    } else {
        Sheet(close) {
            core.importing?.let { ImportProgress(it) }
            if (stamps) {
                LibraryTabs(core)
                StampBrowser(core, close)
            } else {
                AssetBrowser(core, close)
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Sheet(close: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    val state = rememberBottomSheetState(SheetValue.Hidden, setOf(SheetValue.Hidden, SheetValue.Expanded))
    ModalBottomSheet(onDismissRequest = close, sheetState = state, modifier = Modifier.testTag("library-sheet")) {
        Column(Modifier.fillMaxWidth().height(560.dp).padding(horizontal = 24.dp), content = content)
    }
}

/** Assets or Stamps; while an asset is picked for a panel's slot, what to do. */
@Composable
internal fun LibraryTabs(core: Core) {
    if (core.slot != null) {
        Text(
            "Tap the asset to use",
            Modifier.padding(bottom = 8.dp).testTag("library-slot"),
            style = MaterialTheme.typography.titleMedium,
        )
    } else {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Tab("Assets", !core.shelf.stampsTab, "library-assets") { core.shelf.stampsTab = false }
            Tab("Stamps", core.shelf.stampsTab, "library-stamps") { core.shelf.stampsTab = true }
        }
    }
}

@Composable
private fun Tab(name: String, shown: Boolean, tag: String, onShow: () -> Unit) {
    FilterChip(selected = shown, onClick = onShow, label = { Text(name) }, modifier = Modifier.testTag(tag))
}

/** A search field over the library. */
@Composable
internal fun SearchField(hint: String, tag: String, modifier: Modifier = Modifier, onSearch: (String) -> Unit) {
    var text by remember { mutableStateOf("") }
    // A first search shows everything there is.
    LaunchedEffect(Unit) { onSearch("") }
    OutlinedTextField(
        value = text,
        onValueChange = {
            text = it
            onSearch(it)
        },
        placeholder = { Text(hint) },
        singleLine = true,
        shape = RoundedCornerShape(24.dp),
        modifier = modifier.fillMaxWidth().testTag(tag),
    )
}

/** The palette, as in the desktop's library dock: colour for new colourable objects (or what the hint says). */
@Composable
internal fun LibraryPalette(core: Core) {
    PaletteRow(
        core.palette,
        current = core.color,
        hint = core.paletteHint,
        tag = "palette",
        onPick = { core.send(Intent.PickColor(it)) },
        modifier = Modifier.padding(bottom = 12.dp),
    )
}

/** The Assets tab: search and importing, the filters and the palette in as few lines as fit, and the assets found. */
@Composable
private fun AssetBrowser(core: Core, close: () -> Unit) {
    var browsing by remember { mutableStateOf(false) }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        LibraryTabs(core)
        SearchField("Search the library", "library-search", Modifier.weight(1f)) { core.send(Intent.SearchAssets(it)) }
        ImportMenu(imports(core))
    }
    FlowRow(
        Modifier.padding(vertical = 8.dp),
        itemVerticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            AssetFilters(core, browsing) { browsing = !browsing }
        }
        LibraryPalette(core)
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            ThumbnailSize(core)
        }
    }
    FoundAssets(core, if (browsing) 280.dp else 0.dp, close)
}

/** The Assets tab on a phone: all but the assets in two lines, the second one scrolling sideways. */
@Composable
private fun LowAssetBrowser(core: Core, close: () -> Unit) {
    var browsing by remember { mutableStateOf(false) }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        LibraryTabs(core)
        SearchField("Search the library", "library-search", Modifier.weight(1f)) { core.send(Intent.SearchAssets(it)) }
        ImportMenu(imports(core))
        TextButton(close, Modifier.testTag("library-close")) { Text("Close") }
    }
    Row(
        Modifier.horizontalScroll(rememberScrollState()),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        AssetFilters(core, browsing) { browsing = !browsing }
        LibraryPalette(core)
        ThumbnailSize(core)
    }
    FoundAssets(core, if (browsing) 240.dp else 0.dp, close)
}

/** The assets found, beside the categories to browse where these have a [width]. */
@Composable
private fun FoundAssets(core: Core, width: Dp, close: () -> Unit) {
    val library = core.library
    Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        if (width > 0.dp) BrowseTree(core, library?.browse.orEmpty(), Modifier.width(width).fillMaxHeight())
        AssetGrid(core, library, close)
    }
}

/** What narrows the library. */
@Composable
private fun AssetFilters(core: Core, browsing: Boolean, onBrowse: () -> Unit) {
    val library = core.library
    val category = core.activeTool?.assetCategory.orEmpty()
    FilterChip(
        selected = library?.forTool == true,
        onClick = { core.send(Intent.LibraryForTool(library?.forTool != true)) },
        label = { Text(if (category.isEmpty()) "For this tool" else "For this tool: $category") },
        modifier = Modifier.testTag("library-for-tool"),
    )
    FilterChip(
        selected = library?.recent == true,
        onClick = { core.send(Intent.LibraryRecent(library?.recent != true)) },
        label = { Text("Recent") },
        modifier = Modifier.testTag("library-recent"),
    )
    FilterChip(
        selected = browsing,
        onClick = onBrowse,
        label = { Text("Browse") },
        modifier = Modifier.testTag("library-browse"),
    )
    val filters = library?.filters.orEmpty()
    if (filters.isNotEmpty()) {
        TextButton({ core.send(Intent.ClearFilters) }, Modifier.testTag("library-clear")) {
            Text("Clear: $filters", maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

/** The ways to import assets, with the dialogs they open. */
@Composable
private fun imports(core: Core): List<MenuEntry> {
    val importing = core.importing?.running == true
    val choose = rememberFilePicker("Put the packs into Documents/MapSloth and use Import packs.", core.packs::import)
    var sharing by remember { mutableStateOf(false) }
    if (sharing) SharesDialog(core.shares, core.importing?.takeIf { it.running }) { sharing = false }
    return listOf(
        MenuEntry(tag = "import-packs", "Import packs", !importing) { core.send(Intent.ImportPacks) },
        MenuEntry("choose-packs", "Choose packs…", !importing, choose),
        MenuEntry("network-shares", "Network share…") {
            core.shares.seek(Sought.PACKS)
            sharing = true
        },
        MenuEntry("import-folder", "Import images…", !importing) { core.send(Intent.ImportFolder) },
    )
}

@Composable
private fun ImportMenu(entries: List<MenuEntry>) {
    var open by remember { mutableStateOf(false) }
    Box {
        OutlinedButton({ open = true }, Modifier.testTag("library-import")) { Text("Import ▾") }
        MenuEntries(entries, open) { open = false }
    }
}

/** How many assets there are, and how large they show. */
@Composable
private fun ThumbnailSize(core: Core) {
    val count = core.library?.assets?.size ?: 0
    Text(
        if (count == 1) "1 asset" else "$count assets",
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        style = MaterialTheme.typography.bodySmall,
    )
    ValueSlider(
        core.shelf.thumbnailSize.toDouble(),
        Shelf.SIZES.start.toDouble(),
        Shelf.SIZES.endInclusive.toDouble(),
        { core.shelf.thumbnailSize = it.toFloat() },
        Modifier.width(120.dp).testTag("thumbnail-size").semantics { contentDescription = "Thumbnail size" },
    )
}

@Composable
private fun AssetGrid(core: Core, library: LibraryView?, close: () -> Unit) {
    val assets = library?.assets.orEmpty()
    var located by remember { mutableStateOf<AssetSummary?>(null) }
    located?.let { asset -> LocationDialog(asset.name, core.shelf.files(asset.hash)) { located = null } }
    if (assets.isEmpty()) {
        Text(
            if (core.shelf.empty) {
                "Your asset library is empty. Import packs from Documents/MapSloth, any other folder or a " +
                    "network share, or a folder of images."
            } else {
                library?.note.orEmpty().ifEmpty { "Nothing found." }
            },
            Modifier.padding(top = 24.dp),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
    // A new search shows from the top, whatever was scrolled to before.
    val grid = rememberLazyGridState()
    LaunchedEffect(library?.top) { grid.scrollToItem(0) }
    LazyVerticalGrid(
        GridCells.Adaptive(core.shelf.thumbnailSize.dp),
        Modifier.fillMaxSize().testTag("library-grid"),
        grid,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        items(assets, key = { it.hash }) { asset ->
            val image by rememberThumbnail(core, asset.hash)
            LibraryTile(
                "asset:${asset.hash}",
                asset.name,
                image,
                picked = asset.hash == library?.picked,
                onHold = { located = asset },
            ) {
                val slot = core.slot
                core.send(
                    if (slot == null) {
                        Intent.PickAsset(asset.hash)
                    } else {
                        Intent.Panel(PanelEvent.Drop(slot.id, slot.index, asset.hash))
                    },
                )
                close()
            }
        }
    }
}

/** A thing in the library: its picture and name, and a line [about] it; [onHold] runs when it is held. */
@Composable
internal fun LibraryTile(
    tag: String,
    name: String,
    image: ImageBitmap?,
    picked: Boolean,
    about: String = "",
    onHold: (() -> Unit)? = null,
    onPick: () -> Unit,
) {
    val accent = MaterialTheme.colorScheme.tertiary
    Column(
        Modifier.clip(RoundedCornerShape(12.dp))
            .background(if (picked) accent.copy(alpha = 0.12f) else MaterialTheme.colorScheme.surfaceVariant)
            .border(
                if (picked) 2.dp else 1.dp,
                if (picked) accent else MaterialTheme.colorScheme.outlineVariant,
                RoundedCornerShape(12.dp)
            )
            .combinedClickable(onLongClick = onHold, onClick = onPick)
            .testTag(tag)
            .padding(8.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Box(Modifier.fillMaxWidth().aspectRatio(1.25f), contentAlignment = Alignment.Center) {
            if (image != null) {
                Image(
                    image,
                    contentDescription = name,
                    contentScale = ContentScale.Fit,
                    modifier = Modifier.fillMaxSize()
                )
            }
        }
        Text(name, style = MaterialTheme.typography.labelMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
        if (about.isNotEmpty()) Text(about, style = MaterialTheme.typography.bodySmall, maxLines = 1)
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
