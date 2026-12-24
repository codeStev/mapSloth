package app.mapsloth.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import app.mapsloth.bridge.Core
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.mapsloth_session.Answer

/** A file or folder to pick: its name, a line about it, and its path. */
private data class Pickable(val name: String, val about: String, val path: String)

/** Asks for one of the maps in the shared folder (the desktop's file dialog). */
@Composable
fun PickMapDialog(core: Core) = PickDialog(core, "Pick a map", "No maps in Documents/MapSloth yet.", "pick-map") {
    core.mapCards().map { Pickable(it.name, it.meta, it.path) }
}

/** Asks for a folder of images in the shared folder. */
@Composable
fun PickFolderDialog(core: Core) = PickDialog(
    core,
    "Import a folder of images",
    "No folders with images in Documents/MapSloth yet: copy one there first.",
    "pick-folder",
) {
    core.imageFolders().map { Pickable(it.relativeTo(core.folder).path, "", it.path) }
}

/** One of what [find] reads (off the main thread), or [none]. */
@Composable
private fun PickDialog(core: Core, title: String, none: String, tag: String, find: () -> List<Pickable>) {
    val found by produceState<List<Pickable>?>(null) { value = withContext(Dispatchers.IO) { find() } }
    AlertDialog(
        onDismissRequest = { core.answer(Answer.Path(null)) },
        title = { Text(title) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                if (found?.isEmpty() == true) Text(none)
                found?.forEach { item ->
                    Column(
                        Modifier.fillMaxWidth().testTag("$tag:${item.name}")
                            .clickable { core.answer(Answer.Path(item.path)) }
                            .padding(vertical = 12.dp),
                    ) {
                        Text(item.name)
                        if (item.about.isNotEmpty()) {
                            Text(
                                item.about,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                style = MaterialTheme.typography.bodySmall,
                            )
                        }
                    }
                }
            }
        },
        confirmButton = { TextButton({ core.answer(Answer.Path(null)) }) { Text("Cancel") } },
    )
}
