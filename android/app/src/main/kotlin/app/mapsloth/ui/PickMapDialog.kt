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
import uniffi.mapsloth_session.MapCard

/** Asks for one of the maps in the shared folder (the desktop's file dialog). */
@Composable
fun PickMapDialog(core: Core) {
    val maps by produceState<List<MapCard>?>(null) { value = withContext(Dispatchers.IO) { core.mapCards() } }
    AlertDialog(
        onDismissRequest = { core.answer(Answer.Path(null)) },
        title = { Text("Pick a map") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                if (maps?.isEmpty() == true) Text("No maps in Documents/MapSloth yet.")
                maps?.forEach { map ->
                    Column(
                        Modifier.fillMaxWidth().testTag("pick-map:${map.name}")
                            .clickable { core.answer(Answer.Path(map.path)) }
                            .padding(vertical = 12.dp),
                    ) {
                        Text(map.name)
                        Text(
                            map.meta,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            style = MaterialTheme.typography.bodySmall,
                        )
                    }
                }
            }
        },
        confirmButton = { TextButton({ core.answer(Answer.Path(null)) }) { Text("Cancel") } },
    )
}
