package app.mapsloth.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Checkbox
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import app.mapsloth.bridge.Core
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.mapsloth_session.Answer
import uniffi.mapsloth_session.PathRequest

/** A file or folder to pick: its name, a line about it, and its path. */
private data class Pickable(val name: String, val about: String, val path: String)

/** The files with [extension] in the shared folder, by their name in there. */
private fun files(core: Core, extension: String) = core.files(extension).map {
    Pickable(it.relativeTo(core.folder).path.removeSuffix(".$extension"), "", it.path)
}

/** Asks for one of the files in the shared folder [request] is about (the desktop's file dialog). */
@Composable
fun PickFileDialog(core: Core, request: PathRequest.Open) {
    val extension = request.filters.first().extensions.first()
    val (title, what, tag) = when (extension) {
        "slothmap" -> Triple("Pick a map", "maps", "pick-map")
        "slothpack" -> Triple("Open a pack", "own packs", "pick-pack")
        else -> Triple("Open a collection", "collections", "pick-collection")
    }
    PickDialog(core, title, "No $what in Documents/MapSloth yet.", tag) { files(core, extension) }
}

/** Asks for maps in the shared folder to add to the collection. */
@Composable
fun PickMapsDialog(core: Core, extension: String) = PickFilesDialog(
    core,
    "Add maps to the collection",
    "No maps in Documents/MapSloth yet.",
    "Add",
    "pick-maps",
    extension,
)

/** Asks for mods in the shared folder to install (ADR-0135). */
@Composable
fun PickModsDialog(core: Core, extension: String) = PickFilesDialog(
    core,
    "Install mods",
    "No mods (.$extension files) in Documents/MapSloth. They can also come from another folder or app " +
        "(Choose mods…) or from a network share.",
    "Install",
    "pick-mods",
    extension,
)

/** Any number of the files with [extension] in the shared folder, or [none]. */
@Composable
private fun PickFilesDialog(
    core: Core,
    title: String,
    none: String,
    confirm: String,
    tag: String,
    extension: String,
) {
    val found by produceState<List<Pickable>?>(null) { value = withContext(Dispatchers.IO) { files(core, extension) } }
    var picked by remember { mutableStateOf(emptySet<String>()) }
    FormDialog(
        title,
        { core.answer(Answer.Paths(emptyList())) },
        confirm = {
            TextButton(
                { core.answer(Answer.Paths(found.orEmpty().map { it.path }.filter { it in picked })) },
                Modifier.testTag("$tag-add"),
                enabled = picked.isNotEmpty(),
            ) { Text(confirm) }
        },
        dismiss = { TextButton({ core.answer(Answer.Paths(emptyList())) }) { Text("Cancel") } },
        gap = 0.dp,
    ) {
        if (found?.isEmpty() == true) Text(none)
        found?.forEach { file ->
            val on = file.path in picked
            Row(
                Modifier.fillMaxWidth().testTag("$tag:${file.name}")
                    .toggleable(on, role = Role.Checkbox) {
                        picked = if (on) picked - file.path else picked + file.path
                    }
                    .padding(vertical = 12.dp),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Checkbox(checked = on, onCheckedChange = null)
                Text(file.name)
            }
        }
    }
}

/** Asks for a folder of images in the shared folder. */
@Composable
fun PickFolderDialog(core: Core) = PickDialog(
    core,
    "Choose a folder of images",
    "No folders with images in Documents/MapSloth yet: copy one there first.",
    "pick-folder",
) {
    core.imageFolders().map { Pickable(it.relativeTo(core.folder).path, "", it.path) }
}

/** One of what [find] reads (off the main thread), or [none]. */
@Composable
private fun PickDialog(core: Core, title: String, none: String, tag: String, find: () -> List<Pickable>) {
    val found by produceState<List<Pickable>?>(null) { value = withContext(Dispatchers.IO) { find() } }
    FormDialog(
        title,
        { core.answer(Answer.Path(null)) },
        confirm = { TextButton({ core.answer(Answer.Path(null)) }) { Text("Cancel") } },
        gap = 0.dp,
    ) {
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
}
