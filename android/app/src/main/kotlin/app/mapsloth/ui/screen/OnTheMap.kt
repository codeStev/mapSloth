package app.mapsloth.ui.screen

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.mapsloth.bridge.Core
import app.mapsloth.ui.AppIcons
import app.mapsloth.ui.MapCards
import app.mapsloth.ui.NamedIconButton
import app.mapsloth.ui.lowScreen
import app.mapsloth.ui.parts
import app.mapsloth.ui.pathIcon
import kotlinx.coroutines.delay
import uniffi.mapsloth_session.Arrange
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.SnapMode
import uniffi.mapsloth_session.ToolKey

/** What lies on the map: the bar of the draft or the selection, the cards and the hint. */
@Composable
internal fun OnTheMap(core: Core, window: MapWindow) {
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

/** The tool's other mode, named [label], for fingers: the pen has its button for it. */
@Composable
private fun TouchSwitch(core: Core, label: String) {
    val on = core.touch.other
    FilterChip(
        selected = on,
        onClick = { core.touch.switchOther() },
        label = { Text(label, maxLines = 1) },
        modifier = Modifier.testTag("touch-switch"),
        leadingIcon = if (on) {
            { Icon(pathIcon(AppIcons.DONE), contentDescription = null, Modifier.size(18.dp)) }
        } else {
            null
        },
    )
}

/** The active tool's hint, its switch for fingers, the snapping switch and Fit. */
@Composable
private fun HintPill(core: Core, modifier: Modifier) {
    Row(
        modifier.clip(RoundedCornerShape(14.dp))
            .background(MaterialTheme.colorScheme.surface.copy(alpha = 0.9f))
            .border(1.dp, MaterialTheme.colorScheme.outlineVariant, RoundedCornerShape(14.dp))
            .padding(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val hint = core.activeTool?.hint.orEmpty()
        // There the hint starts folded, so the map stays free.
        val low = lowScreen()
        // A tap shows all of it, another folds it again.
        var whole by remember(hint) { mutableStateOf(false) }
        // The switches get their room first, the hint what is left.
        if (hint.isNotEmpty() && (whole || !low)) {
            Text(
                hint,
                Modifier.testTag("hint").weight(1f, fill = false).widthIn(max = 380.dp)
                    .clickable { whole = !whole }.padding(horizontal = 10.dp),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodySmall,
                maxLines = if (whole) Int.MAX_VALUE else 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (low && whole) return@Row
        if (low && hint.isNotEmpty()) {
            NamedIconButton(
                "How this tool works",
                AppIcons.HELP,
                { whole = true },
                Modifier.testTag("hint"),
                tint = MaterialTheme.colorScheme.onSurface,
            )
        }
        core.activeTool?.touchSwitch?.let { TouchSwitch(core, it) }
        val snap = when (core.snapMode) {
            SnapMode.OFF -> "Snap: off"
            SnapMode.CELLS -> "Snap: cells"
            SnapMode.HALF_CELLS -> "Snap: half cells"
            SnapMode.CENTERS -> "Snap: centers"
        }
        // Grid snapping for moving and drawing; new assets go where they
        // are put (ADR-0097: a switch, as a tablet has no Ctrl).
        TextButton(onClick = { core.nextSnap() }, Modifier.testTag("snap")) { Text(snap, maxLines = 1) }
        NamedIconButton(
            "Fit the map",
            AppIcons.FIT,
            { core.send(Intent.FitView) },
            Modifier.testTag("fit"),
            tint = MaterialTheme.colorScheme.onSurface,
        )
    }
}

/** What a button of the selection's bar shows and does;
 * [tag] is the scenario element's id (ADR-0108). */
private data class Action(val tag: String, val label: String, val icon: String, val intents: List<Intent>)

private val OBJECT_ACTIONS = listOf(
    Action(tag = "duplicate", "Duplicate", "M8 8h12v12H8zM4 16V4h12", listOf(Intent.Copy(false), Intent.Paste(null))),
    Action(tag = "turn", "Turn 90°", "M20 12a8 8 0 1 1-3-6.2M20 4v5h-5", listOf(Intent.Rotate(90.0))),
    Action(tag = "to-front", "To front", "M12 20V8M6 14l6-6 6 6M5 4h14", listOf(Intent.Arrange(Arrange.TO_FRONT))),
    Action(tag = "forward", "Forward", "M12 19V5M6 11l6-6 6 6", listOf(Intent.Arrange(Arrange.FORWARD))),
    Action(tag = "back", "Back", "M12 5v14M6 13l6 6 6-6", listOf(Intent.Arrange(Arrange.BACKWARD))),
    Action(tag = "to-back", "To back", "M12 4v12M6 10l6 6 6-6M5 20h14", listOf(Intent.Arrange(Arrange.TO_BACK))),
)

private val DELETE = Action(
    tag = "delete",
    "Delete",
    "M4 7h16M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3",
    listOf(Intent.Delete),
)

/**
 * The selection's actions: for objects (what `copy` is enabled for)
 * duplicate, turn and arrange; for anything selected, delete.
 */
@Composable
private fun SelectionBar(core: Core, modifier: Modifier) {
    val actions = (if ("copy" in core.enabled) OBJECT_ACTIONS else emptyList()) + DELETE
    // Wraps where the map is narrow (panels on both sides).
    FlowRow(
        modifier.clip(RoundedCornerShape(14.dp)).background(MaterialTheme.colorScheme.surfaceVariant)
            .border(1.dp, MaterialTheme.colorScheme.outlineVariant, RoundedCornerShape(14.dp))
            .padding(6.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        for (action in actions) {
            val ink = if (action === DELETE) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurface
            Column(
                Modifier.height(48.dp).clip(RoundedCornerShape(10.dp))
                    .clickable { action.intents.forEach { core.send(it) } }
                    .testTag(action.tag)
                    .padding(horizontal = 10.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.Center,
            ) {
                Icon(pathIcon(action.icon), contentDescription = null, Modifier.size(20.dp), tint = ink)
                Text(action.label, color = ink, style = MaterialTheme.typography.labelSmall)
            }
        }
    }
}

/**
 * While a tool draws something (a wall, a path, a floor): Done, Undo
 * point and Cancel, the desktop's Enter, Backspace and Esc (ADR-0055).
 */
@Composable
private fun DraftBar(core: Core, modifier: Modifier) {
    Row(
        modifier.clip(RoundedCornerShape(14.dp)).background(MaterialTheme.colorScheme.surfaceVariant)
            .border(1.dp, MaterialTheme.colorScheme.outlineVariant, RoundedCornerShape(14.dp))
            .padding(6.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        TextButton(onClick = { core.send(Intent.Cancel) }, Modifier.testTag("cancel")) { Text("Cancel") }
        TextButton(onClick = { core.send(Intent.Delete) }, Modifier.testTag("undo-point")) { Text("Undo point") }
        Button(onClick = { core.send(Intent.ToolKey(ToolKey.Enter)) }, Modifier.testTag("done")) { Text("Done") }
    }
}
