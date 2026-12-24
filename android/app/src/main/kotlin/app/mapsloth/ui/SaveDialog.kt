package app.mapsloth.ui

import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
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
import androidx.compose.ui.text.input.ImeAction
import app.mapsloth.bridge.Core
import app.mapsloth.bridge.freeName
import app.mapsloth.bridge.mapFile
import uniffi.mapsloth_session.Answer
import uniffi.mapsloth_session.PathRequest
import java.io.File

/** Why a name can't be a file's. */
const val NOT_A_NAME = "A file can't have this name (not empty or very long, no leading dot, none of \\ / : * ? \" < > |)."

/**
 * Asks what to call the map (the desktop's save dialog): a name nothing in
 * the folder has yet is suggested, and a map already there is only
 * replaced when the button says so.
 */
@Composable
fun SaveDialog(core: Core, request: PathRequest.Save) {
    val extension = request.filter.extensions.first()
    val folder = core.saveFolder(extension)
    // Maps and collections; a print goes with the exports, where Share and Print find it.
    val map = folder == core.folder
    var name by remember(request) { mutableStateOf(freeName(folder, request.suggested, extension)) }
    val file: File? = mapFile(folder, name, extension)
    val taken = file?.exists() == true
    val save = { if (file != null) core.answer(Answer.Path(file.path)) }
    AlertDialog(
        onDismissRequest = { core.answer(Answer.Path(null)) },
        title = {
            Text(
                when {
                    !map -> "Save the print"
                    extension == "slothmap" -> "Save the map"
                    else -> "Save the collection"
                },
            )
        },
        text = {
            OutlinedTextField(
                value = name,
                onValueChange = { name = it },
                label = { Text("Name") },
                supportingText = {
                    Text(
                        when {
                            file == null -> NOT_A_NAME
                            taken -> "There is a file with this name already: saving replaces it."
                            map -> "Saved in Documents/MapSloth"
                            else -> "Saved in Documents/MapSloth/Exports"
                        },
                    )
                },
                isError = file == null || taken,
                singleLine = true,
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                // The keyboard's Done never replaces a file: that takes the button.
                keyboardActions = KeyboardActions(onDone = { if (!taken) save() }),
                modifier = Modifier.testTag("save-name"),
            )
        },
        confirmButton = {
            TextButton(onClick = save, Modifier.testTag("save-confirm"), enabled = file != null) {
                Text(if (taken) "Replace" else "Save")
            }
        },
        dismissButton = {
            TextButton(onClick = { core.answer(Answer.Path(null)) }) { Text("Cancel") }
        },
    )
}
