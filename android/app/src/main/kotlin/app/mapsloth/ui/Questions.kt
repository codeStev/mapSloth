package app.mapsloth.ui

import androidx.compose.foundation.layout.Row
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import app.mapsloth.bridge.Core
import uniffi.mapsloth_session.Answer
import uniffi.mapsloth_session.Event
import uniffi.mapsloth_session.PathRequest
import uniffi.mapsloth_session.SaveChoice

/** What the session asks, one at a time. */
@Composable
fun Questions(core: Core) {
    when (val question = core.questions.firstOrNull()) {
        null -> {}
        is Event.AskSaveChanges -> AlertDialog(
            onDismissRequest = { core.answer(Answer.SaveChanges(SaveChoice.CANCEL)) },
            title = { Text("Save changes to “${question.map}”?") },
            confirmButton = {
                TextButton(onClick = { core.answer(Answer.SaveChanges(SaveChoice.SAVE)) }) {
                    Text("Save")
                }
            },
            dismissButton = {
                Row {
                    TextButton(onClick = { core.answer(Answer.SaveChanges(SaveChoice.DISCARD)) }) {
                        Text("Don't save")
                    }
                    TextButton(onClick = { core.answer(Answer.SaveChanges(SaveChoice.CANCEL)) }) {
                        Text("Cancel")
                    }
                }
            },
        )
        is Event.AskPath -> when (val request = question.v1) {
            is PathRequest.Save -> SaveDialog(core, request)
            is PathRequest.Open -> PickFileDialog(core, request)
            is PathRequest.Folder -> PickFolderDialog(core)
            // Core answers these itself.
            is PathRequest.Export -> {}
        }
        is Event.AskInstallMod -> InstallModQuestion(core, question)
        is Event.AskMaps -> PickMapsDialog(core, question.filter.extensions.first())
        is Event.AskMods -> PickModsDialog(core, question.filter.extensions.first())
        is Event.AskImages -> PickImagesDialog(core)
        is Event.Error -> AlertDialog(
            onDismissRequest = { core.questions.removeFirstOrNull() },
            title = { Text(question.title) },
            text = { Text(question.message) },
            confirmButton = {
                TextButton(onClick = { core.questions.removeFirstOrNull() }) { Text("OK") }
            },
        )
        is Event.AskRestore -> AlertDialog(
            onDismissRequest = {},
            title = { Text("Restore unsaved changes?") },
            text = {
                val place = question.file?.let { " ($it)" }.orEmpty()
                Text(
                    "MapSloth closed without saving “${question.map}”$place. The last " +
                        "autosave is from ${question.saved}.\n\nRestore it? “Delete” deletes the autosave.",
                )
            },
            confirmButton = {
                TextButton(onClick = { core.answer(Answer.Restore(true)) }) { Text("Restore") }
            },
            dismissButton = {
                TextButton(onClick = { core.answer(Answer.Restore(false)) }) { Text("Delete") }
            },
        )
        is Event.AskImportRestricted -> AlertDialog(
            onDismissRequest = { core.answer(Answer.ImportRestricted(false)) },
            title = { Text("Packs asking not to be read") },
            text = {
                Text(
                    "The authors of these packs ask other mapping software not to read them:\n\n" +
                        question.packs.joinToString("\n") { "• $it" } +
                        "\n\nImport them anyway for your own use?",
                )
            },
            confirmButton = {
                TextButton(onClick = { core.answer(Answer.ImportRestricted(true)) }) { Text("Import anyway") }
            },
            dismissButton = {
                TextButton(onClick = { core.answer(Answer.ImportRestricted(false)) }) { Text("Cancel") }
            },
        )
        is Event.AskUpdateScene -> AlertDialog(
            onDismissRequest = { core.answer(Answer.SendScene(false)) },
            title = { Text("Update the scene?") },
            text = {
                Text(
                    "“${question.world}” has the scene “${question.name}” from an earlier send. Update it?\n\n" +
                        "MapSloth replaces its own walls, doors, lights, regions and images; tokens, notes and " +
                        "what you added in Foundry stay.",
                )
            },
            confirmButton = {
                TextButton(onClick = { core.answer(Answer.SendScene(true)) }, Modifier.testTag("send-scene")) {
                    Text("Update")
                }
            },
            dismissButton = {
                TextButton(onClick = { core.answer(Answer.SendScene(false)) }) { Text("Cancel") }
            },
        )
        is Event.AskReplaceScene -> AlertDialog(
            onDismissRequest = { core.answer(Answer.SendScene(false)) },
            title = { Text("Replace that scene's walls and lights?") },
            text = {
                Text(
                    "MapSloth didn't send the scene picked in “${question.world}”. Updating it with this map " +
                        "replaces all its walls, doors, lights, regions and levels (and their images); tokens, " +
                        "notes, tiles and drawings stay.\n\nUpdate it?",
                )
            },
            confirmButton = {
                TextButton(onClick = { core.answer(Answer.SendScene(true)) }, Modifier.testTag("send-scene")) {
                    Text("Replace")
                }
            },
            dismissButton = {
                TextButton(onClick = { core.answer(Answer.SendScene(false)) }) { Text("Cancel") }
            },
        )
        is Event.AskShrinkMap -> AlertDialog(
            onDismissRequest = { core.answer(Answer.ShrinkMap(false)) },
            title = { Text("Remove cells?") },
            text = {
                Text(
                    "This leaves ${question.lost} outside the map. They stay in the map file and come back when the " +
                        "map grows again; terrain painted there is cut off (Undo brings it back).",
                )
            },
            confirmButton = {
                TextButton(onClick = { core.answer(Answer.ShrinkMap(true)) }, Modifier.testTag("shrink-map")) {
                    Text("Remove the cells")
                }
            },
            dismissButton = {
                TextButton(onClick = { core.answer(Answer.ShrinkMap(false)) }) { Text("Cancel") }
            },
        )
        is Event.AskReplaceFiles -> AlertDialog(
            onDismissRequest = { core.answer(Answer.ReplaceFiles(false)) },
            title = { Text("Replace the export?") },
            text = {
                Text(
                    "There is an export with this name already. This replaces:\n\n" + question.files.joinToString("\n")
                )
            },
            confirmButton = {
                TextButton(onClick = { core.answer(Answer.ReplaceFiles(true)) }, Modifier.testTag("replace-files")) {
                    Text("Replace")
                }
            },
            dismissButton = {
                TextButton(onClick = { core.answer(Answer.ReplaceFiles(false)) }) { Text("Cancel") }
            },
        )
        is Event.AskRemoveMod -> AlertDialog(
            onDismissRequest = { core.answer(Answer.RemoveMod(false)) },
            title = { Text("Remove the mod?") },
            text = {
                Text(
                    "Deletes “${question.name}” from the mods folder, with its tools and commands. What it drew " +
                        "stays. To have it again, install its file again.",
                )
            },
            confirmButton = {
                TextButton({ core.answer(Answer.RemoveMod(true)) }, Modifier.testTag("mod-remove-yes")) {
                    Text("Remove")
                }
            },
            dismissButton = {
                TextButton({ core.answer(Answer.RemoveMod(false)) }) { Text("Cancel") }
            },
        )
        is Event.AskRemoveTerrain -> AlertDialog(
            onDismissRequest = { core.answer(Answer.RemoveTerrain(false)) },
            title = { Text("Remove the terrain?") },
            text = {
                Text(
                    "Removes everything painted with the Terrain tool on the ground of ${question.level}. It gets " +
                        "transparent there (levels below show through in VTTs). Undo brings it back.",
                )
            },
            confirmButton = {
                TextButton(onClick = { core.answer(Answer.RemoveTerrain(true)) }) { Text("Remove") }
            },
            dismissButton = {
                TextButton(onClick = { core.answer(Answer.RemoveTerrain(false)) }) { Text("Cancel") }
            },
        )
        // The rest arrives with the features that ask it (phase 4).
        else -> LaunchedEffect(question) { core.questions.removeFirstOrNull() }
    }
}
