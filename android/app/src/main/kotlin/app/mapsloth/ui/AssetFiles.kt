package app.mapsloth.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import uniffi.mapsloth_android.AssetFile

/** Where an asset is stored (ADR-0095): each pack, its file and the path in it; held, the text can be copied. */
@Composable
fun AssetFiles(files: List<AssetFile>) {
    val quiet = MaterialTheme.colorScheme.onSurfaceVariant
    val small = MaterialTheme.typography.bodySmall
    if (files.isEmpty()) {
        Text("Not in the library: its pack isn't imported.", color = quiet, style = small)
        return
    }
    SelectionContainer(Modifier.testTag("asset-files")) {
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            files.forEach {
                Column {
                    Text(it.pack, style = MaterialTheme.typography.labelLarge)
                    Text(shown(it.file), color = quiet, style = small)
                    if (it.inside.isNotEmpty()) Text(it.inside, color = quiet, style = small)
                }
            }
        }
    }
}

/** A path as it is; of an address (ADR-0116) the file's name, the rest means nothing to the user. */
private fun shown(file: String): String =
    if ("://" in file) "${file.substringAfterLast('/')} (from another app)" else file

/** Where the asset [name] is stored. */
@Composable
fun LocationDialog(name: String, files: List<AssetFile>, onClose: () -> Unit) {
    AlertDialog(
        onDismissRequest = onClose,
        title = { Text(name) },
        text = { Column(Modifier.verticalScroll(rememberScrollState())) { AssetFiles(files) } },
        confirmButton = { TextButton(onClose, Modifier.testTag("location-close")) { Text("Close") } },
    )
}
