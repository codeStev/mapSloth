package app.mapsloth.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import app.mapsloth.bridge.Core
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.mapsloth_session.Answer
import java.io.File

/** Asks for images in the shared folder for the pack being built (ADR-0131). There may be thousands. */
@Composable
fun PickImagesDialog(core: Core) {
    val found by produceState<List<File>?>(null) { value = withContext(Dispatchers.IO) { core.images() } }
    var picked by remember { mutableStateOf(emptySet<String>()) }
    RoomyDialog(
        "Add images to the pack",
        "pick-images-cancel",
        { core.answer(Answer.Paths(emptyList())) },
        actions = {
            Button(
                { core.answer(Answer.Paths(found.orEmpty().map { it.path }.filter { it in picked })) },
                Modifier.testTag("pick-images-add"),
                enabled = picked.isNotEmpty(),
            ) { Text(if (picked.isEmpty()) "Add" else "Add ${picked.size}") }
        },
    ) {
        if (found?.isEmpty() == true) Text("No images in Documents/MapSloth yet: copy some there first.")
        LazyColumn(Modifier.weight(1f)) {
            items(found.orEmpty()) { file ->
                val on = file.path in picked
                val name = file.relativeTo(core.folder).path
                Row(
                    Modifier.fillMaxWidth().testTag("pick-images:$name")
                        .toggleable(on, role = Role.Checkbox) {
                            picked = if (on) picked - file.path else picked + file.path
                        }
                        .padding(vertical = 12.dp),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Checkbox(checked = on, onCheckedChange = null)
                    Text(name)
                }
            }
        }
    }
}
