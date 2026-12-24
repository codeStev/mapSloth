package app.mapsloth.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import app.mapsloth.bridge.Core
import app.mapsloth.bridge.isFileName
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.Point

/** The largest side of a map, in cells (the desktop's). */
private const val LARGEST = 1000

private fun cells(typed: String): Int? = typed.trim().toIntOrNull()?.takeIf { it in 1..LARGEST }

/** Asks for a new map's size (the open map's, unless typed otherwise) and starts it ([onCreate] follows). */
@Composable
fun NewMapDialog(core: Core, onClose: () -> Unit, onCreate: () -> Unit = {}) {
    var width by remember { mutableStateOf(core.mapInfo?.width?.toString().orEmpty()) }
    var height by remember { mutableStateOf(core.mapInfo?.height?.toString().orEmpty()) }
    var name by remember { mutableStateOf("") }
    val x = cells(width)
    val y = cells(height)
    val named = core.collection != null && name.isNotBlank()
    AlertDialog(
        onDismissRequest = onClose,
        title = { Text("New map") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(
                    "Size in grid cells, up to $LARGEST a side. Cells can be added or removed later in Map settings.",
                    style = MaterialTheme.typography.bodySmall,
                )
                Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    Side("Width", width, x == null, Modifier.weight(1f).testTag("new-map-width")) { width = it }
                    Side("Height", height, y == null, Modifier.weight(1f).testTag("new-map-height")) { height = it }
                }
                if (core.collection != null) CollectionName(name) { name = it }
            }
        },
        confirmButton = {
            TextButton(
                onClick = {
                    if (x != null && y != null) {
                        onClose()
                        val size = Point(x.toDouble(), y.toDouble())
                        core.send(if (named) Intent.NewMapInCollection(name, size) else Intent.NewMap(size))
                        onCreate()
                    }
                },
                Modifier.testTag("create-map"),
                enabled = x != null && y != null && (!named || isFileName(name)),
            ) { Text("Create") }
        },
        dismissButton = { TextButton(onClick = onClose) { Text("Cancel") } },
    )
}

/** What a map of the open collection is called, saved beside it; none: a map on its own. */
@Composable
private fun CollectionName(typed: String, onType: (String) -> Unit) {
    val wrong = typed.isNotBlank() && !isFileName(typed)
    OutlinedTextField(
        value = typed,
        onValueChange = onType,
        label = { Text("In the collection as") },
        supportingText = { Text(if (wrong) NOT_A_NAME else "Empty: a map on its own") },
        isError = wrong,
        singleLine = true,
        modifier = Modifier.testTag("new-map-name"),
    )
}

@Composable
private fun Side(label: String, typed: String, wrong: Boolean, modifier: Modifier, onType: (String) -> Unit) {
    OutlinedTextField(
        value = typed,
        onValueChange = onType,
        label = { Text(label) },
        isError = wrong,
        singleLine = true,
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
        modifier = modifier,
    )
}
