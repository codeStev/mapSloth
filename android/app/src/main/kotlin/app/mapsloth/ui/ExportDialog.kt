package app.mapsloth.ui

import androidx.compose.foundation.layout.fillMaxWidth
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
import app.mapsloth.bridge.Core
import app.mapsloth.bridge.isFileName
import uniffi.mapsloth_session.Intent

/**
 * Format, resolution, the name and what gets written (the desktop's export
 * dialog, ADR-0027), for this map or [allMaps] of the collection. Each
 * export gets a folder of its own under `Exports`; replacing one asks
 * first.
 */
@Composable
fun ExportDialog(core: Core, allMaps: Boolean, onCheck: () -> Unit, onClose: () -> Unit) {
    LaunchedEffect(core) { core.send(Intent.Check(force = true)) }
    val choice = remember { ExportChoice(core, allMaps) }
    val view = remember(core.exporting, choice.format, choice.resolution) {
        core.exports.view(choice.format, choice.resolution)
    }
    val collection = remember(choice.resolution) { core.exports.all(choice.resolution) }
    val all = collection?.takeIf { choice.all }
    FormDialog(
        if (all == null) "Export the map" else "Export all maps",
        onClose,
        confirm = {
            Button(
                onClick = {
                    onClose()
                    choice.start(core)
                },
                Modifier.testTag("export-confirm"),
                enabled = (all != null || choice.named) && !view.running,
            ) { Text("Export") }
        },
        dismiss = { TextButton(onClick = onClose) { Text("Cancel") } },
        beside = {
            (all?.summary ?: view.summary).forEach { Text(it, style = MaterialTheme.typography.bodySmall) }
            // The checklist is about the open map only.
            if (all == null) Issues(core.checklist?.issues?.toInt() ?: 0, "export-check", onCheck)
            if (view.running) Text("An export is still running.", color = MaterialTheme.colorScheme.primary)
        },
    ) {
        if (collection != null) {
            val maps = listOf("This map", "All maps of ${collection.collection}")
            OptionMenu(maps[if (choice.all) 1 else 0], maps, "export-maps") { choice.all = it == 1 }
        }
        if (all == null) {
            OptionMenu(view.formats.getOrElse(choice.format) { "" }, view.formats, "export-format") {
                choice.format = it
            }
        } else {
            Text("Format: ${all.format}")
        }
        OptionMenu("Images: ${view.images.getOrElse(choice.images) { "" }}", view.images, "export-images") {
            choice.images = it
        }
        val sizes = view.resolutions.map { "$it px per cell" }
        OptionMenu(sizes.getOrElse(choice.resolution) { "" }, sizes, "export-resolution") { choice.resolution = it }
        if (all == null) ExportName(choice)
    }
}

/** What the dialog has set. */
private class ExportChoice(core: Core, allMaps: Boolean) {
    var all by mutableStateOf(allMaps)
    var format by mutableIntStateOf(0)
    var resolution by mutableIntStateOf(core.exports.resolution)
    var images by mutableIntStateOf(core.exports.images)
    var name by mutableStateOf(core.title.removeSuffix(" *"))
    val named get() = isFileName(name)

    fun start(core: Core) = when {
        all -> core.exports.startAll(images, resolution)
        else -> core.exports.start(format, images, resolution, name.trim())
    }
}

@Composable
private fun ExportName(choice: ExportChoice) {
    OutlinedTextField(
        value = choice.name,
        onValueChange = { choice.name = it },
        label = { Text("Name") },
        supportingText = {
            Text(if (choice.named) "In Documents/MapSloth/Exports/${choice.name.trim()}" else NOT_A_NAME)
        },
        isError = !choice.named,
        singleLine = true,
        modifier = Modifier.fillMaxWidth().testTag("export-name"),
    )
}

/** How many things the checklist says need a look; a tap shows them. */
@Composable
internal fun Issues(count: Int, tag: String, onCheck: () -> Unit) {
    if (count == 0) return
    val what = if (count == 1) "1 thing needs a look first" else "$count things need a look first"
    TextButton(onClick = onCheck, Modifier.testTag(tag)) { Text(what) }
}
