package app.mapsloth

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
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
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.ToolInfo

/**
 * The open map (the design's "Tablet · Map"): the bar with the title and
 * undo/redo, the tool rail, the map with the modifier chips and the hint.
 */
@Composable
fun MapScreen(core: Core, onBack: () -> Unit) {
    BackHandler(onBack = onBack)
    Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background).systemBarsPadding()) {
        MapBar(core, onBack)
        Row(Modifier.weight(1f)) {
            ToolRail(core)
            core.panel?.let { panel ->
                val title = if (panel.inspects) "Selected" else core.activeTool?.name.orEmpty()
                ToolPanelView(core, panel, title, Modifier.width(320.dp).fillMaxHeight())
            }
            Box(Modifier.weight(1f).fillMaxHeight()) {
                MapView(core, Modifier.fillMaxSize())
                ModifierChips(core, Modifier.align(Alignment.BottomStart).padding(16.dp))
                HintPill(core, Modifier.align(Alignment.BottomEnd).padding(16.dp))
            }
        }
        Text(
            core.status,
            Modifier.testTag("status").fillMaxWidth().background(MaterialTheme.colorScheme.surface)
                .padding(horizontal = 16.dp, vertical = 8.dp),
            style = MaterialTheme.typography.bodySmall,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun MapBar(core: Core, onBack: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().height(64.dp).background(MaterialTheme.colorScheme.surface)
            .padding(start = 8.dp, end = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        IconButton(onClick = onBack, Modifier.testTag("back")) {
            Icon(pathIcon(AppIcons.BACK), contentDescription = "Back to your maps")
        }
        Text(
            core.title,
            Modifier.testTag("title").weight(1f).padding(start = 4.dp),
            style = MaterialTheme.typography.titleMedium,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        IconButton(onClick = { core.send(Intent.Undo) }, Modifier.testTag("undo"), enabled = core.canUndo) {
            Icon(pathIcon(AppIcons.UNDO), contentDescription = "Undo")
        }
        IconButton(onClick = { core.send(Intent.Redo) }, Modifier.testTag("redo"), enabled = core.canRedo) {
            Icon(pathIcon(AppIcons.REDO), contentDescription = "Redo")
        }
        TextButton(onClick = { core.send(Intent.SaveMap) }, Modifier.testTag("save")) { Text("Save") }
    }
}

/** The tools as a navigation rail; the active one highlighted. */
@Composable
private fun ToolRail(core: Core) {
    Column(
        Modifier.width(88.dp).fillMaxHeight().background(MaterialTheme.colorScheme.surface)
            .verticalScroll(rememberScrollState()).padding(top = 8.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        for (tool in core.tools) {
            RailItem(tool, active = tool.id == core.activeTool?.id) {
                core.send(Intent.SelectTool(tool.id))
            }
        }
    }
}

@Composable
private fun RailItem(tool: ToolInfo, active: Boolean, onClick: () -> Unit) {
    val ink = if (active) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant
    Column(
        Modifier.width(80.dp).height(64.dp).clip(RoundedCornerShape(12.dp))
            .clickable(onClick = onClick)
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
            Modifier.width(56.dp).height(32.dp).clip(RoundedCornerShape(16.dp))
                .background(if (active) ink.copy(alpha = 0.14f) else Color.Transparent),
            contentAlignment = Alignment.Center,
        ) {
            if (tool.icon.isNotEmpty()) {
                Icon(pathIcon(tool.icon), contentDescription = null, Modifier.size(22.dp), tint = ink)
            } else {
                Text(tool.name.take(1), color = ink)
            }
        }
        Spacer(Modifier.height(4.dp))
        Text(tool.name, color = ink, style = MaterialTheme.typography.labelMedium, maxLines = 1)
    }
}

/** Shift and Ctrl on screen: held for the tool while on (ADR-0097). */
@Composable
private fun ModifierChips(core: Core, modifier: Modifier) {
    Row(
        modifier.clip(RoundedCornerShape(14.dp)).background(MaterialTheme.colorScheme.surface.copy(alpha = 0.9f))
            .border(1.dp, MaterialTheme.colorScheme.outlineVariant, RoundedCornerShape(14.dp))
            .padding(6.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Chip("Shift", "shift", core.shift) { core.shift = !core.shift }
        Chip("Ctrl", "ctrl", core.ctrl) { core.ctrl = !core.ctrl }
    }
}

@Composable
private fun Chip(label: String, tag: String, on: Boolean, onClick: () -> Unit) {
    val accent = Color(0xFF6CC4E8)
    Box(
        Modifier.height(40.dp).clip(RoundedCornerShape(10.dp))
            .then(
                if (on) Modifier.background(accent)
                else Modifier.border(1.dp, MaterialTheme.colorScheme.outline, RoundedCornerShape(10.dp)),
            )
            .clickable(onClick = onClick)
            .testTag(tag)
            .semantics { selected = on }
            .padding(horizontal = 14.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(label, color = if (on) MaterialTheme.colorScheme.background else MaterialTheme.colorScheme.onSurface)
    }
}

/** The active tool's hint and Fit. */
@Composable
private fun HintPill(core: Core, modifier: Modifier) {
    Row(
        modifier.clip(RoundedCornerShape(14.dp)).background(MaterialTheme.colorScheme.surface.copy(alpha = 0.9f))
            .border(1.dp, MaterialTheme.colorScheme.outlineVariant, RoundedCornerShape(14.dp))
            .padding(start = 16.dp, top = 6.dp, end = 6.dp, bottom = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        val hint = core.activeTool?.hint.orEmpty()
        if (hint.isNotEmpty()) {
            Text(
                hint,
                Modifier.testTag("hint").width(360.dp),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodySmall,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
        IconButton(onClick = { core.send(Intent.FitView) }, Modifier.testTag("fit")) {
            Icon(pathIcon(AppIcons.FIT), contentDescription = "Fit the map")
        }
    }
}
