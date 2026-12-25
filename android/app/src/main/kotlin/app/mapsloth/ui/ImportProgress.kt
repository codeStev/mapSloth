package app.mapsloth.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import uniffi.mapsloth_session.ImportView

/** How far the import is, or what came in. */
@Composable
internal fun ImportProgress(import: ImportView) {
    Column(
        Modifier.fillMaxWidth().padding(vertical = 4.dp).testTag("import-progress"),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Text(import.text, Modifier.testTag("import-text"), style = MaterialTheme.typography.bodySmall)
        if (import.running) {
            val share = import.share
            if (share == null) {
                LinearProgressIndicator(Modifier.fillMaxWidth())
            } else {
                LinearProgressIndicator({ share }, Modifier.fillMaxWidth())
            }
        }
    }
}
