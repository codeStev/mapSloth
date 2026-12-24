package app.mapsloth.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableDoubleStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.mapsloth.bridge.Core
import uniffi.mapsloth_android.LevelsView
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.LayerRow
import uniffi.mapsloth_session.LevelFields
import uniffi.mapsloth_session.LevelRow
import uniffi.mapsloth_session.TargetLayer

/**
 * The levels, the current one's layers, and the settings of both (the
 * desktop's *Levels and layers* tree and the sections under it, ADR-0032,
 * ADR-0043). New objects go on the highlighted layer.
 */
@Composable
fun LevelsPanel(core: Core, onClose: () -> Unit, modifier: Modifier = Modifier) {
    val view = core.levels ?: return
    val focus = LocalFocusManager.current
    // A field being typed in applies first, to what it belongs to.
    val send: (Intent) -> Unit = {
        focus.clearFocus()
        core.send(it)
    }
    Column(
        modifier.background(MaterialTheme.colorScheme.surface).imePadding()
            .verticalScroll(rememberScrollState()).padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text("Levels and layers", Modifier.weight(1f), style = MaterialTheme.typography.titleLarge)
            TextButton(
                onClick = {
                    focus.clearFocus()
                    onClose()
                },
                Modifier.testTag("levels-close"),
            ) { Text("Close") }
        }
        Tree(view, send)
        AddButtons(send)
        HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
        LevelSettings(core, view, send)
        view.layer?.let { layer ->
            HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
            LayerSettings(core, view, layer, send)
        }
    }
}

/** The levels, top first; the current one is open and shows its layers. */
@Composable
private fun Tree(view: LevelsView, send: (Intent) -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
        for (level in view.levels) {
            LevelItem(level) { send(Intent.SwitchLevel(level.index)) }
            if (level.current) {
                view.layers.forEach { layer -> LayerItem(layer, send) }
            }
        }
    }
}

@Composable
private fun LevelItem(level: LevelRow, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 48.dp).clip(RoundedCornerShape(8.dp)).clickable(onClick = onClick)
            .testTag("level:${level.index}").semantics { selected = level.current }.padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(
            level.name,
            Modifier.weight(1f),
            color = if (level.current) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface,
            style = MaterialTheme.typography.titleSmall,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        Small(level.meta)
    }
}

@Composable
private fun LayerItem(layer: LayerRow, send: (Intent) -> Unit) {
    val accent = MaterialTheme.colorScheme.primary
    Row(
        Modifier.fillMaxWidth().padding(start = 12.dp).heightIn(min = 48.dp).clip(RoundedCornerShape(8.dp))
            .background(if (layer.target) accent.copy(alpha = 0.14f) else Color.Transparent)
            .clickable { send(Intent.TargetLayer(layer.id)) }
            .testTag("layer:${layer.name}").semantics { selected = layer.target },
        verticalAlignment = Alignment.CenterVertically,
    ) {
        IconButton(onClick = { send(Intent.ToggleLayerVisible(layer.id)) }) {
            Icon(
                pathIcon(if (layer.visible) AppIcons.SHOWN else AppIcons.HIDDEN),
                contentDescription = if (layer.visible) "Hide ${layer.name}" else "Show ${layer.name}",
            )
        }
        IconButton(
            onClick = { send(Intent.ToggleLayerLocked(layer.id)) },
            Modifier.testTag("layer-lock:${layer.name}"),
        ) {
            Icon(
                pathIcon(if (layer.locked) AppIcons.LOCKED else AppIcons.UNLOCKED),
                contentDescription = if (layer.locked) "Unlock ${layer.name}" else "Lock ${layer.name}",
                tint = if (layer.locked) accent else MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Column(Modifier.weight(1f).padding(vertical = 6.dp)) {
            Text(layer.name, maxLines = 1, overflow = TextOverflow.Ellipsis)
            // What it is for, what it holds, how it goes to Foundry.
            val about = listOf(layer.role, layer.count, layer.tiles).filter { it.isNotEmpty() }
            if (about.isNotEmpty()) Small(about.joinToString(" · "))
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun AddButtons(send: (Intent) -> Unit) {
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        OutlinedButton(onClick = { send(Intent.AddLevel(below = false)) }, Modifier.testTag("add-level")) {
            Text("+ Level above")
        }
        OutlinedButton(onClick = { send(Intent.AddLevel(below = true)) }, Modifier.testTag("add-level-below")) {
            Text("+ Level below")
        }
        OutlinedButton(onClick = { send(Intent.AddLayer) }, Modifier.testTag("add-layer")) { Text("+ Layer") }
    }
}

@Composable
private fun LevelSettings(core: Core, view: LevelsView, send: (Intent) -> Unit) {
    val level = view.level
    Section("LEVEL")
    CommitField(
        "Name",
        level.name,
        view.revision,
        "level-name",
        Modifier.fillMaxWidth(),
        onCommit = { core.send(Intent.RenameLevel(it)) }
    )
    Heights(core, level, view.revision)
    val others = view.levels.filter { !it.current }
    if (others.isNotEmpty()) {
        OptionMenu(
            "Move selection to…",
            others.map { it.name },
            "selection-to-level",
            enabled = core.selected,
        ) { send(Intent.MoveSelectionToLevel(others[it].index)) }
    }
    TextButton(onClick = { send(Intent.RemoveTerrain) }, Modifier.testTag("remove-terrain")) {
        Text("Remove this level's terrain…")
    }
    RemoveButton("Remove level", others.isNotEmpty(), Modifier.testTag("remove-level")) { send(Intent.RemoveLevel) }
}

/** Where the level's floor is and how high it is, in the grid's unit. */
@Composable
private fun Heights(core: Core, level: LevelFields, revision: ULong) {
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        CommitField(
            "Floor at (${level.unit})",
            level.elevation,
            revision,
            "level-elevation",
            Modifier.weight(1f),
            KeyboardType.Decimal,
        ) { core.send(Intent.SetLevelHeights(elevation = it, height = level.height)) }
        CommitField(
            "Height (${level.unit})",
            level.height,
            revision,
            "level-height",
            Modifier.weight(1f),
            KeyboardType.Decimal,
        ) { core.send(Intent.SetLevelHeights(elevation = level.elevation, height = it)) }
    }
}

@Composable
private fun LayerSettings(core: Core, view: LevelsView, layer: TargetLayer, send: (Intent) -> Unit) {
    Section("LAYER")
    CommitField(
        "Name",
        layer.name,
        view.revision,
        "layer-name",
        Modifier.fillMaxWidth(),
        onCommit = { core.send(Intent.RenameLayer(it)) }
    )
    val roles = core.layerRoles
    OptionMenu(roles.getOrNull(layer.kind.toInt())?.name.orEmpty(), roles.map { it.name }, "layer-role") {
        send(Intent.SetLayerKind(roles[it].kind))
    }
    Opacity(layer.opacity, view.revision) { send(Intent.SetLayerOpacity(it)) }
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text("Send as tiles (Foundry)", Modifier.weight(1f))
        Switch(
            checked = layer.tiles,
            onCheckedChange = { send(Intent.SetLayerTiles(it)) },
            Modifier.testTag("layer-tiles"),
            enabled = layer.tilesPossible,
        )
    }
    Small(layer.tilesNote)
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        OutlinedButton(onClick = { send(Intent.MoveLayer(1)) }, Modifier.testTag("layer-up")) { Text("Move up") }
        OutlinedButton(onClick = { send(Intent.MoveLayer(-1)) }, Modifier.testTag("layer-down")) { Text("Move down") }
    }
    OutlinedButton(
        onClick = { send(Intent.MoveSelectionToLayer) },
        Modifier.fillMaxWidth().testTag("selection-to-layer"),
        enabled = core.selected,
    ) { Text("Move selection here") }
    RemoveButton("Remove layer", view.canRemoveLayer, Modifier.testTag("remove-layer")) { send(Intent.RemoveLayer) }
}

/** The layer's opacity: applied when the slider is let go (one undo step). */
@Composable
private fun Opacity(opacity: Double, revision: ULong, onDone: (Double) -> Unit) {
    var shown by remember(opacity, revision) { mutableDoubleStateOf(opacity) }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Text("Opacity")
        ValueSlider(
            shown,
            0.0,
            1.0,
            onChange = { shown = it },
            Modifier.weight(1f).testTag("layer-opacity"),
            onDone = { onDone(shown) },
        )
    }
}

/**
 * A field showing [value] that applies once it is left (the keyboard's
 * Done leaves it). [revision]: a refused value makes way for [value].
 */
@Composable
internal fun CommitField(
    label: String,
    value: String,
    revision: ULong,
    tag: String,
    modifier: Modifier = Modifier,
    keyboard: KeyboardType = KeyboardType.Text,
    onCommit: (String) -> Unit,
) {
    var text by remember(value, revision) { mutableStateOf(value) }
    val focus = LocalFocusManager.current
    OutlinedTextField(
        value = text,
        onValueChange = { text = it },
        label = { Text(label) },
        singleLine = true,
        keyboardOptions = KeyboardOptions(keyboardType = keyboard, imeAction = ImeAction.Done),
        keyboardActions = KeyboardActions(onDone = { focus.clearFocus() }),
        modifier = modifier.testTag(tag).onFocusChanged { if (!it.isFocused && text != value) onCommit(text) },
    )
}

@Composable
private fun RemoveButton(label: String, enabled: Boolean, modifier: Modifier, onClick: () -> Unit) {
    TextButton(onClick, modifier, enabled) {
        Text(label, color = if (enabled) MaterialTheme.colorScheme.error else Color.Unspecified)
    }
}

@Composable
internal fun Section(title: String) {
    Text(title, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.labelSmall)
}

@Composable
private fun Small(text: String) {
    Text(text, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
}
