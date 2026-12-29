package app.mapsloth.ui.screen

import android.content.res.Configuration
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.mapsloth.bridge.Core
import app.mapsloth.ui.ActivityChip
import app.mapsloth.ui.AppIcons
import app.mapsloth.ui.AssetFiles
import app.mapsloth.ui.ChecklistPanel
import app.mapsloth.ui.CollectionPanel
import app.mapsloth.ui.CommandPalette
import app.mapsloth.ui.ConnectionsDialog
import app.mapsloth.ui.DraftBar
import app.mapsloth.ui.ExportDialog
import app.mapsloth.ui.HintPill
import app.mapsloth.ui.HoverName
import app.mapsloth.ui.LevelsPanel
import app.mapsloth.ui.LibrarySheet
import app.mapsloth.ui.MapCards
import app.mapsloth.ui.MapKeys
import app.mapsloth.ui.MapOverlay
import app.mapsloth.ui.MapSettingsDialog
import app.mapsloth.ui.MapView
import app.mapsloth.ui.ModsDialog
import app.mapsloth.ui.MoreAndViewMenu
import app.mapsloth.ui.MoreMenu
import app.mapsloth.ui.NamedIconButton
import app.mapsloth.ui.NewMapDialog
import app.mapsloth.ui.NoteMarks
import app.mapsloth.ui.PackBuilderDialog
import app.mapsloth.ui.PaletteRow
import app.mapsloth.ui.PanelColumn
import app.mapsloth.ui.PanelParts
import app.mapsloth.ui.PortalLinks
import app.mapsloth.ui.PortalMarks
import app.mapsloth.ui.SelectionBar
import app.mapsloth.ui.SendDialog
import app.mapsloth.ui.ViewMenu
import app.mapsloth.ui.WheelOverlay
import app.mapsloth.ui.lowScreen
import app.mapsloth.ui.parts
import app.mapsloth.ui.pathIcon
import kotlinx.coroutines.delay
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.SelectionColor
import uniffi.mapsloth_session.ToolInfo

/** What lies on the map: the bar of the draft or the selection, the cards and the hint. */
@Composable
private fun OnTheMap(core: Core, window: MapWindow) {
    // Stacked, so on a small map nothing covers the buttons: the cards make
    // do with the room below them.
    Column(Modifier.fillMaxSize()) {
        // A phone has it in the row at the bottom.
        if (core.drafting && !lowScreen()) {
            DraftBar(core, Modifier.align(Alignment.CenterHorizontally).padding(top = 24.dp))
        } else if (core.selected && !core.drafting) {
            SelectionBar(core, Modifier.padding(start = 24.dp, top = 24.dp))
        }
        BottomOfTheMap(core, window, Modifier.weight(1f))
    }
}

/** The cards at the map's bottom left, a phone's status and the hint. */
@Composable
private fun BottomOfTheMap(core: Core, window: MapWindow, modifier: Modifier) {
    Column(
        modifier.fillMaxWidth().padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp, Alignment.Bottom),
    ) {
        MapCards(core, Modifier.weight(1f, fill = false))
        if (lowScreen() && core.drafting) {
            StatusCard(core)
            DraftRow(core, window, Modifier.align(Alignment.End))
        } else if (lowScreen()) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Box(Modifier.weight(1f)) { StatusCard(core) }
                if (!window.panel) PanelButton(core, window)
                HintPill(core, Modifier)
            }
        } else {
            HintPill(core, Modifier.align(Alignment.End))
        }
    }
}

/**
 * A phone's bottom row while something is drawn, so the top of the map
 * stays free to draw on; it wraps where the map is narrow.
 */
@Composable
private fun DraftRow(core: Core, window: MapWindow, modifier: Modifier) {
    FlowRow(
        modifier,
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
        verticalArrangement = Arrangement.spacedBy(8.dp),
        itemVerticalAlignment = Alignment.CenterVertically,
    ) {
        DraftBar(core, Modifier)
        if (!window.panel) PanelButton(core, window)
        HintPill(core, Modifier)
    }
}

/** How long a phone shows a new status. */
private const val STATUS_MS = 6_000L

/**
 * A new status on a phone's map, for a while; a tap shows all of it and
 * keeps it, another drops it. The tool's hint is behind its own button.
 */
@Composable
private fun StatusCard(core: Core) {
    val status = core.status
    var shown by remember(status) { mutableStateOf(status.isNotEmpty() && status != core.activeTool?.hint) }
    var whole by remember(status) { mutableStateOf(false) }
    LaunchedEffect(status, whole) {
        if (!whole) {
            delay(STATUS_MS)
            shown = false
        }
    }
    if (!shown) return
    Text(
        status,
        Modifier.testTag("status").clip(RoundedCornerShape(14.dp))
            .background(MaterialTheme.colorScheme.surface.copy(alpha = 0.9f))
            .clickable { if (whole) shown = false else whole = true }
            .padding(horizontal = 12.dp, vertical = 8.dp),
        style = MaterialTheme.typography.bodySmall,
        maxLines = if (whole) Int.MAX_VALUE else 2,
        overflow = TextOverflow.Ellipsis,
    )
}

/** Opens the tool's panel or the inspector over the map on a phone; a touch of the map folds it. */
@Composable
private fun PanelButton(core: Core, window: MapWindow) {
    val parts = core.panel?.let(::parts) ?: return
    if (!parts.hasOwn && parts.selected.isEmpty()) return
    FilledTonalButton(
        onClick = {
            window.right = null
            window.panel = true
        },
        Modifier.testTag("open-panel"),
    ) { Text(if (parts.hasOwn) "Settings" else "Selected") }
}

/** What is open over the map. */
@Composable
private fun Dialogs(core: Core, window: MapWindow) {
    if (window.settings) MapSettingsDialog(core) { window.settings = false }
    if (window.export) {
        ExportDialog(
            core,
            window.exportAll,
            onCheck = {
                window.export = false
                window.right = RightPanel.CHECKLIST
            },
            onClose = { window.export = false },
        )
    }
    if (window.creating) NewMapDialog(core, { window.creating = false }, window.creatingInCollection)
    if (window.library || core.slot != null) {
        LibrarySheet(core) {
            window.library = false
            core.slot = null
        }
    }
    if (window.commands) CommandPalette(core) { window.commands = false }
    if (core.vtt.sending) {
        SendDialog(core) {
            core.vtt.closeSend()
            window.right = RightPanel.CHECKLIST
        }
    }
    if (core.vtt.connecting) ConnectionsDialog(core)
    if (core.buildingPack) PackBuilderDialog(core)
    if (core.showingMods) ModsDialog(core)
}

/** What a panel shows below the tool's widgets: the selection's colour, the selected portal's link, the asset's file. */
@Composable
private fun Extras(core: Core) {
    SelectionColorRow(core)
    core.portals?.takeIf { it.selected }?.let { PortalLinks(core, it) }
    core.file?.let {
        Text(it.title, Modifier.testTag("file-row"), style = MaterialTheme.typography.labelLarge)
        AssetFiles(it.files)
    }
}

/**
 * The open map (the design's "Tablet · Map"): the bar with the title and
 * undo/redo, the tool rail, the map with the modifier chips and the hint.
 */
@Composable
fun MapScreen(core: Core, onBack: () -> Unit) {
    BackHandler(onBack = onBack)
    // Back cancels what is being drawn first, as Esc does on the desktop,
    // and closes the tool wheel.
    BackHandler(enabled = core.drafting || core.toolWheel != null) { core.send(Intent.Cancel) }
    val window = remember(core) { MapWindow(core, onBack) }
    DisposableEffect(window) {
        core.window = { window.run(it) }
        onDispose { core.window = {} }
    }
    Dialogs(core, window)
    MapKeys(
        core,
        { window.run(it) },
        Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background).systemBarsPadding(),
    ) {
        MapBar(core, window, onBack)
        Row(Modifier.weight(1f)) {
            ToolRail(core, window)
            if (lowScreen()) PanelsOverMap(core, window) else PanelsBesideMap(core, window)
        }
        // On a phone it shows on the map, while it is new.
        if (!lowScreen()) StatusLine(core)
    }
}

@Composable
private fun StatusLine(core: Core) {
    // One line; a tap shows all of a longer one.
    var whole by remember(core.status) { mutableStateOf(false) }
    // The tool's hint stands on the map already.
    val news = core.status.takeIf { it != core.activeTool?.hint }.orEmpty()
    Text(
        news,
        Modifier.testTag("status").clickable { whole = !whole }.fillMaxWidth()
            .background(MaterialTheme.colorScheme.surface).padding(horizontal = 16.dp, vertical = 8.dp),
        style = MaterialTheme.typography.bodySmall,
        maxLines = if (whole) Int.MAX_VALUE else 1,
        overflow = TextOverflow.Ellipsis,
    )
}

/** The map with everything drawn on it. */
@Composable
private fun MapArea(core: Core, window: MapWindow, modifier: Modifier) {
    Box(modifier) {
        MapView(core, Modifier.fillMaxSize())
        PortalMarks(core.portals, Modifier.fillMaxSize())
        NoteMarks(core.notes, Modifier.fillMaxSize())
        MapOverlay(core.overlay, Modifier.fillMaxSize())
        // While the tool wheel is open, nothing lies in its way.
        val wheel = core.toolWheel
        if (wheel != null) WheelOverlay(wheel, Modifier.fillMaxSize()) else OnTheMap(core, window)
    }
}

/** A tablet's panels: the tool's at the left of the map, one at its right. */
@Composable
private fun RowScope.PanelsBesideMap(core: Core, window: MapWindow) {
    val parts = core.panel?.let(::parts)
    if (parts?.hasOwn == true) ToolSettings(core, parts, Modifier.width(320.dp).fillMaxHeight())
    MapArea(core, window, Modifier.weight(1f).fillMaxHeight())
    // One panel at the right, so the map keeps its room.
    val shown = Modifier.width(360.dp).fillMaxHeight()
    val right = window.right
    BackHandler(enabled = right != null) { window.right = null }
    if (right != null) {
        ShownPanel(core, window, right, shown)
    } else if (parts != null && parts.selected.isNotEmpty()) {
        Inspector(core, parts, shown)
    }
}

/**
 * A phone's panels (ADR-0130): over the map, one at a time. A touch of
 * the map folds the tool's panel and the inspector away.
 */
@Composable
private fun RowScope.PanelsOverMap(core: Core, window: MapWindow) {
    val right = window.right
    val parts = core.panel?.let(::parts)
    val open = right != null || (window.panel && parts != null)
    BackHandler(enabled = open) {
        if (right != null) window.right = null else window.panel = false
    }
    Box(Modifier.weight(1f).fillMaxHeight()) {
        MapArea(core, window, Modifier.fillMaxSize().onTouch { window.panel = false })
        val over = Modifier.width(320.dp).fillMaxHeight().shadow(8.dp)
        if (right != null) {
            ShownPanel(core, window, right, over.align(Alignment.CenterEnd))
        } else if (window.panel && parts?.hasOwn == true) {
            ToolSettings(core, parts, over.align(Alignment.CenterStart))
        } else if (window.panel && parts != null && parts.selected.isNotEmpty()) {
            Inspector(core, parts, over.align(Alignment.CenterEnd))
        }
    }
}

/** Tells of every touch that starts here, and leaves it to what is touched. */
private fun Modifier.onTouch(touched: () -> Unit): Modifier = pointerInput(Unit) {
    awaitEachGesture {
        awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
        touched()
    }
}

@Composable
private fun ToolSettings(core: Core, parts: PanelParts, modifier: Modifier) {
    // Each tool's panel starts anew: at the top, nothing typed.
    key(core.panel?.tool) {
        PanelColumn(
            core,
            core.activeTool?.let { title(it) }.orEmpty(),
            parts.own,
            parts.footer,
            modifier.testTag("tool-panel"),
        ) { Extras(core) }
    }
}

@Composable
private fun Inspector(core: Core, parts: PanelParts, modifier: Modifier) {
    PanelColumn(core, "Selected", parts.selected, emptyList(), modifier.testTag("inspector")) { Extras(core) }
}

/** The panel opened from the bar. */
@Composable
private fun ShownPanel(core: Core, window: MapWindow, panel: RightPanel, modifier: Modifier) {
    val close = { window.right = null }
    when (panel) {
        RightPanel.LEVELS -> LevelsPanel(core, close, modifier.testTag("levels-panel"))
        RightPanel.COLLECTION -> CollectionPanel(
            core,
            onNewMap = { window.create(inCollection = true) },
            onExport = { window.export(all = true) },
            onClose = close,
            modifier.testTag("collection-panel-shown"),
        )
        RightPanel.CHECKLIST -> ChecklistPanel(core, close, modifier.testTag("checklist-panel"))
    }
}

@Composable
private fun MapBar(core: Core, window: MapWindow, onBack: () -> Unit) {
    val low = lowScreen()
    Row(
        Modifier.fillMaxWidth().height(if (low) 48.dp else 64.dp).background(MaterialTheme.colorScheme.surface)
            .padding(start = 8.dp, end = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        NamedIconButton("Back to your maps", AppIcons.BACK, onBack, Modifier.testTag("back"))
        Text(
            core.title,
            Modifier.testTag("title").weight(1f).padding(start = 4.dp),
            style = MaterialTheme.typography.titleMedium,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        ActivityChip(core)
        NamedIconButton("Undo", AppIcons.UNDO, { core.send(Intent.Undo) }, Modifier.testTag("undo"), core.canUndo)
        NamedIconButton("Redo", AppIcons.REDO, { core.send(Intent.Redo) }, Modifier.testTag("redo"), core.canRedo)
        OutlinedButton(
            onClick = { window.right = if (window.right == RightPanel.LEVELS) null else RightPanel.LEVELS },
            Modifier.testTag("levels"),
        ) {
            Text(core.levels?.level?.name.orEmpty(), Modifier.testTag("level"), maxLines = 1)
        }
        if (core.collection != null && !low) {
            OutlinedButton(
                onClick = {
                    window.right = if (window.right == RightPanel.COLLECTION) null else RightPanel.COLLECTION
                },
                Modifier.testTag("collection"),
            ) { Text("Maps") }
        }
        OutlinedButton(onClick = { window.library = true }, Modifier.testTag("library")) { Text("Library") }
        if (low) {
            MoreAndViewMenu(core, moreOnPhone(core, window))
        } else {
            ViewMenu(core)
            TextButton(onClick = { core.send(Intent.SaveMap) }, Modifier.testTag("save")) { Text("Save") }
            Button(onClick = { window.export(all = false) }, Modifier.testTag("export")) { Text("Export…") }
            MoreMenu(more(core, window))
        }
    }
}

/** The tool's name, with its key while a keyboard is attached. */
@Composable
private fun title(tool: ToolInfo): String {
    val typing = LocalConfiguration.current.keyboard == Configuration.KEYBOARD_QWERTY
    val key = tool.shortcut?.takeIf { typing } ?: return tool.name
    return "${tool.name} (${key.uppercase()})"
}

/** The tools as a navigation rail, a line between their groups; the active one highlighted. A phone shows names on hover. */
@Composable
private fun ToolRail(core: Core, window: MapWindow) {
    val low = lowScreen()
    Column(
        Modifier.width(if (low) 56.dp else 88.dp).fillMaxHeight().background(MaterialTheme.colorScheme.surface)
            .verticalScroll(rememberScrollState()).padding(top = 8.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        for ((index, tool) in core.tools.withIndex()) {
            if (index > 0 && core.tools[index - 1].group != tool.group) {
                HorizontalDivider(
                    Modifier.width(if (low) 32.dp else 48.dp),
                    color = MaterialTheme.colorScheme.outlineVariant,
                )
            }
            val active = tool.id == core.activeTool?.id
            RailItem(tool, active) {
                // On a phone the active tool folds its panel, or opens it.
                window.panel = !active || !window.panel
                window.right = window.right.takeUnless { low }
                if (!active || !low) core.send(Intent.SelectTool(tool.id))
            }
        }
    }
}

@Composable
private fun RailItem(tool: ToolInfo, active: Boolean, onClick: () -> Unit) {
    val ink = if (active) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant
    val low = lowScreen()
    val touch = remember { MutableInteractionSource() }
    Column(
        Modifier.width(if (low) 48.dp else 80.dp).height(if (low) 44.dp else 64.dp).clip(RoundedCornerShape(12.dp))
            .clickable(touch, ripple(), onClick = onClick)
            .testTag("tool:${tool.id}")
            .semantics {
                role = Role.Tab
                selected = active
                contentDescription = tool.name
            },
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Box(
            Modifier.width(if (low) 44.dp else 56.dp).height(32.dp).clip(RoundedCornerShape(16.dp))
                .background(if (active) ink.copy(alpha = 0.14f) else Color.Transparent),
            contentAlignment = Alignment.Center,
        ) {
            if (tool.icon.isNotEmpty()) {
                Icon(pathIcon(tool.icon), contentDescription = null, Modifier.size(22.dp), tint = ink)
            } else {
                Text(tool.name.take(1), color = ink)
            }
        }
        if (low) {
            HoverName(title(tool), touch, beside = true)
            return@Column
        }
        Spacer(Modifier.height(4.dp))
        Text(tool.name, color = ink, style = MaterialTheme.typography.labelMedium, maxLines = 1)
    }
}

/**
 * The selection's Colour row (the desktop inspector's): shown while the
 * selected objects take a colour; a swatch recolours only them.
 */
@Composable
private fun SelectionColorRow(core: Core) {
    val now = core.selectionColor
    if (now is SelectionColor.Nothing) return
    Text("COLOUR", color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.labelSmall)
    PaletteRow(
        core.palette,
        current = now,
        hint = if (now is SelectionColor.Mixed) "The selected objects have different colours" else null,
        tag = "selection-colour",
        onPick = { core.send(Intent.RecolorSelection(it)) },
    )
}
