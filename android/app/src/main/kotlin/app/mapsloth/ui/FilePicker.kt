package app.mapsloth.ui

import android.content.ActivityNotFoundException
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts.OpenMultipleDocuments
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag

/**
 * Opens Android's file picker and hands on the addresses of the files
 * picked. Packs and mods have no type of their own: all files show. On a
 * device without a file picker (or with it switched off) it names the
 * [other] way instead.
 */
@Composable
internal fun rememberFilePicker(other: String, picked: (List<String>) -> Unit): () -> Unit {
    var missing by remember { mutableStateOf(false) }
    val picker = rememberLauncherForActivityResult(OpenMultipleDocuments()) { uris ->
        picked(uris.map { it.toString() })
    }
    if (missing) {
        AlertDialog(
            onDismissRequest = { missing = false },
            title = { Text("No file picker") },
            text = {
                Text(
                    "Android's file picker (the app “Files”) is missing or switched off on this device. $other",
                    Modifier.testTag("no-file-picker"),
                )
            },
            confirmButton = { TextButton({ missing = false }) { Text("OK") } },
        )
    }
    return {
        try {
            picker.launch(arrayOf("*/*"))
        } catch (_: ActivityNotFoundException) {
            missing = true
        }
    }
}
