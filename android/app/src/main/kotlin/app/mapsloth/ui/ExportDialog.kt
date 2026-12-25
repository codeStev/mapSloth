package app.mapsloth.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import app.mapsloth.bridge.Core
import app.mapsloth.bridge.isFileName
import uniffi.mapsloth_session.Intent
import java.io.File

/**
 * Format, resolution, the name and what gets written (the desktop's export
 * dialog, ADR-0027). Each export gets a folder of its own under
 * `Exports`; replacing one asks first.
 */
@Composable
fun ExportDialog(core: Core, onCheck: () -> Unit, onClose: () -> Unit) {
    LaunchedEffect(core) { core.send(Intent.Check(force = true)) }
    var format by remember { mutableIntStateOf(0) }
    var resolution by remember { mutableIntStateOf(core.exports.resolution) }
    var images by remember { mutableIntStateOf(core.exports.images) }
    var name by remember { mutableStateOf(core.title.removeSuffix(" *")) }
    val view = remember(core.exporting, format, resolution) { core.exports.view(format, resolution) }
    val named = isFileName(name)
    AlertDialog(
        onDismissRequest = onClose,
        title = { Text("Export the map") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(12.dp)) {
                OptionMenu(view.formats.getOrElse(format) { "" }, view.formats, "export-format") { format = it }
                OptionMenu(
                    "Images: ${view.images.getOrElse(images) { "" }}",
                    view.images,
                    "export-images"
                ) { images = it }
                val sizes = view.resolutions.map { "$it px per cell" }
                OptionMenu(sizes.getOrElse(resolution) { "" }, sizes, "export-resolution") { resolution = it }
                OutlinedTextField(
                    value = name,
                    onValueChange = { name = it },
                    label = { Text("Name") },
                    supportingText = {
                        Text(if (named) "In Documents/MapSloth/Exports/${name.trim()}" else NOT_A_NAME)
                    },
                    isError = !named,
                    singleLine = true,
                    modifier = Modifier.testTag("export-name"),
                )
                view.summary.forEach { Text(it, style = MaterialTheme.typography.bodySmall) }
                Issues(core.checklist?.issues?.toInt() ?: 0, "export-check", onCheck)
                if (view.running) Text("An export is still running.", color = MaterialTheme.colorScheme.primary)
            }
        },
        confirmButton = {
            Button(
                onClick = {
                    onClose()
                    core.exports.start(format, images, resolution, name.trim())
                },
                Modifier.testTag("export-confirm"),
                enabled = named && !view.running,
            ) { Text("Export") }
        },
        dismissButton = { TextButton(onClick = onClose) { Text("Cancel") } },
    )
}

/** How many things the checklist says need a look; a tap shows them. */
@Composable
internal fun Issues(count: Int, tag: String, onCheck: () -> Unit) {
    if (count == 0) return
    val what = if (count == 1) "1 thing needs a look first" else "$count things need a look first"
    TextButton(onClick = onCheck, Modifier.testTag(tag)) { Text(what) }
}

/** An export finished: what it wrote, to share with other apps. */
@Composable
fun ExportedDialog(files: List<File>, onPrint: (File) -> Unit, onShare: () -> Unit, onClose: () -> Unit) {
    val pdf = files.singleOrNull()?.takeIf { it.extension == "pdf" }
    AlertDialog(
        onDismissRequest = onClose,
        title = { Text("Exported") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
                files.firstOrNull()?.parentFile?.let {
                    val place = if (it.name == "Exports") "Exports" else "Exports/${it.name}"
                    Text("In Documents/MapSloth/$place:")
                }
                files.forEach { Text("• ${it.name}", style = MaterialTheme.typography.bodySmall) }
            }
        },
        confirmButton = {
            Button(onClick = onShare, Modifier.testTag("export-share"), enabled = files.isNotEmpty()) { Text("Share…") }
        },
        dismissButton = {
            Row {
                TextButton(onClick = onClose, Modifier.testTag("export-done")) { Text("Done") }
                pdf?.let { TextButton({ onPrint(it) }, Modifier.testTag("export-print")) { Text("Print…") } }
            }
        },
    )
}
