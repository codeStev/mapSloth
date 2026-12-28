package app.mapsloth.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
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
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import app.mapsloth.bridge.Core
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.PaletteRow
import uniffi.mapsloth_session.WindowChoice

/** What the command that shows a theme starts with; its id follows. */
const val THEME_COMMAND = "theme:"

/**
 * The command palette (the desktop's Ctrl+K): tools, commands, stamps and
 * assets by name. A tap runs a row, Enter the first one.
 */
@Composable
fun CommandPalette(core: Core, onClose: () -> Unit) {
    var text by remember { mutableStateOf("") }
    val field = remember { FocusRequester() }
    LaunchedEffect(Unit) {
        val themes = core.look.themes.map { WindowChoice(THEME_COMMAND + it.id, "Theme: ${it.name}", it.chosen) }
        core.send(Intent.PaletteOpened(core.switches, themes))
        field.requestFocus()
    }
    fun run(index: Int) {
        // Closed first: what it runs may open something else.
        onClose()
        core.send(Intent.RunPaletteRow(index.toULong()))
    }
    val content = @Composable {
        OutlinedTextField(
            value = text,
            onValueChange = {
                text = it
                core.send(Intent.PaletteSearch(it))
            },
            placeholder = { Text("Find a tool, command, stamp or asset") },
            singleLine = true,
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Go),
            keyboardActions = KeyboardActions(onGo = { if (core.found.isNotEmpty()) run(0) }),
            trailingIcon = if (lowScreen()) {
                { TextButton(onClose, Modifier.testTag("command-close")) { Text("Close") } }
            } else {
                null
            },
            modifier = Modifier.fillMaxWidth().focusRequester(field).testTag("command-search"),
        )
        if (core.found.isEmpty()) {
            Text("Nothing found", color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        LazyColumn(Modifier.heightIn(max = 420.dp)) {
            itemsIndexed(core.found) { index, row -> FoundRow(row, index) { run(index) } }
        }
    }
    if (lowScreen()) {
        RoomyWindow(onClose, Modifier.testTag("command-palette")) { content() }
        return
    }
    Dialog(onDismissRequest = onClose) {
        Surface(shape = RoundedCornerShape(20.dp), modifier = Modifier.width(520.dp).testTag("command-palette")) {
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) { content() }
        }
    }
}

/** What was found, under its group's heading if it's the group's first. */
@Composable
private fun FoundRow(row: PaletteRow, index: Int, onClick: () -> Unit) {
    val quiet = MaterialTheme.colorScheme.onSurfaceVariant
    Column {
        if (row.head) {
            Text(
                row.group,
                Modifier.padding(start = 12.dp, top = 8.dp),
                color = quiet,
                style = MaterialTheme.typography.labelMedium,
            )
        }
        Row(
            Modifier.fillMaxWidth().heightIn(min = 48.dp).clickable(onClick = onClick)
                .testTag("command:$index").padding(horizontal = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(row.label, Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(row.detail, color = quiet, style = MaterialTheme.typography.bodySmall, maxLines = 1)
        }
    }
}
