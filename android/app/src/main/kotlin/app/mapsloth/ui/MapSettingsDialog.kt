package app.mapsloth.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import app.mapsloth.bridge.Core
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.Side

/** The sides of the map, in the desktop's order. */
private val SIDES = listOf(Side.LEFT to "Left", Side.RIGHT to "Right", Side.TOP to "Top", Side.BOTTOM to "Bottom")

/** The most cells added or removed at once, as on the desktop. */
private const val MOST_CELLS = 1000

/** The map's size, grid and darkness (the desktop's Map menu). */
@Composable
fun MapSettingsDialog(core: Core, onClose: () -> Unit) {
    val info = core.mapInfo ?: return
    AlertDialog(
        onDismissRequest = onClose,
        title = { Text("Map settings") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(12.dp)) {
                Text("${info.width} × ${info.height} cells", Modifier.testTag("map-size"))
                Resize { side, cells -> core.send(Intent.ResizeMap(side, cells)) }
                Caption(
                    "At the left and top, everything moves along. Removing cells deletes nothing; MapSloth asks " +
                        "first if something would end up outside.",
                )
                Caption("GRID")
                OptionMenu(
                    core.grids.firstOrNull { it.kind == info.grid }?.name.orEmpty(),
                    core.grids.map { it.name },
                    "grid",
                ) { core.send(Intent.SetGridKind(core.grids[it].kind)) }
                Caption("DARKNESS")
                OptionMenu(
                    core.darknesses.getOrNull(info.darkness.toInt())?.name.orEmpty(),
                    core.darknesses.map { it.name },
                    "darkness",
                ) { core.send(Intent.SetDarkness(core.darknesses[it].darkness)) }
            }
        },
        confirmButton = { TextButton(onClick = onClose, Modifier.testTag("map-settings-close")) { Text("Close") } },
    )
}

/** Adds or removes cells at a side. */
@Composable
private fun Resize(onResize: (Side, Int) -> Unit) {
    var side by remember { mutableIntStateOf(0) }
    var typed by remember { mutableStateOf("1") }
    val cells = typed.trim().toIntOrNull()?.takeIf { it in 1..MOST_CELLS }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Box(Modifier.weight(1f)) {
            OptionMenu(SIDES[side].second, SIDES.map { it.second }, "resize-side") { side = it }
        }
        OutlinedTextField(
            value = typed,
            onValueChange = { typed = it },
            label = { Text("Cells") },
            isError = cells == null,
            singleLine = true,
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
            modifier = Modifier.weight(1f).testTag("resize-cells"),
        )
    }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        OutlinedButton(
            onClick = { cells?.let { onResize(SIDES[side].first, it) } },
            Modifier.testTag("resize-add"),
            enabled = cells != null,
        ) { Text("Add") }
        OutlinedButton(
            onClick = { cells?.let { onResize(SIDES[side].first, -it) } },
            Modifier.testTag("resize-remove"),
            enabled = cells != null,
        ) { Text("Remove") }
    }
}

@Composable
private fun Caption(text: String) {
    Text(text, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
}
