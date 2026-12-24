package app.mapsloth.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Checkbox
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedSecureTextField
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import app.mapsloth.bridge.Core
import app.mapsloth.bridge.Vtt
import uniffi.mapsloth_session.ConnView
import uniffi.mapsloth_session.Intent

/** *VTT connections* (ADR-0077): each a relay's address and its API key. */
@Composable
fun ConnectionsDialog(core: Core) {
    val vtt = core.vtt
    val view = vtt.connections ?: return
    AlertDialog(
        onDismissRequest = vtt::closeConnections,
        title = { Text("VTT connections") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(12.dp)) {
                val index = view.index?.toInt()
                if (index != null) {
                    OptionMenu(view.names.getOrElse(index) { "" }, view.names, "conn-names") {
                        core.send(Intent.ConnPicked(it.toULong(), vtt.connection))
                    }
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedButton({ core.send(Intent.ConnAdd(vtt.connection)) }, Modifier.testTag("conn-add")) {
                        Text("Add")
                    }
                    if (index != null) {
                        OutlinedButton({ core.send(Intent.ConnRemove) }, Modifier.testTag("conn-remove")) {
                            Text("Remove")
                        }
                    }
                }
                if (index != null) Fields(core, view)
                if (view.note.isNotEmpty()) Text(view.note, Modifier.testTag("conn-note"))
            }
        },
        confirmButton = {
            TextButton(vtt::closeConnections, Modifier.testTag("conn-close")) { Text("Done") }
        },
        dismissButton = {
            TextButton(
                onClick = { core.send(Intent.ConnCheck(vtt.connection)) },
                Modifier.testTag("conn-check"),
                enabled = view.index != null && !view.busy,
            ) { Text("Check connection") }
        },
    )
}

/** The connection shown: its name, address, key and image size. */
@Composable
private fun Fields(core: Core, view: ConnView) {
    val vtt = core.vtt
    val form = vtt.connection
    Text(
        "${view.kind} (REST API relay)",
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        style = MaterialTheme.typography.bodySmall,
    )
    OutlinedTextField(
        value = form.name,
        onValueChange = { vtt.connection = form.copy(name = it) },
        label = { Text("Name") },
        singleLine = true,
        modifier = Modifier.fillMaxWidth().testTag("conn-name"),
    )
    OutlinedTextField(
        value = form.url,
        onValueChange = { vtt.connection = form.copy(url = it) },
        label = { Text("Relay address") },
        singleLine = true,
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
        modifier = Modifier.fillMaxWidth().testTag("conn-url"),
    )
    KeyField(vtt, view.kept)
    if (view.kept.isNotEmpty()) {
        TextButton({ core.send(Intent.ConnForgetKey) }, Modifier.testTag("conn-forget")) { Text("Forget the key") }
    }
    Tick("Smaller images", form.smaller, "conn-smaller") { vtt.connection = form.copy(smaller = it) }
}

/**
 * The API key being typed. Its state is only remembered, not saveable:
 * Android would write a saveable one to disk.
 */
@Composable
private fun KeyField(vtt: Vtt, kept: String) {
    val typed = remember { TextFieldState(vtt.connection.key) }
    // Taken by the session, or another connection's fields came.
    val held = vtt.connection.key
    LaunchedEffect(held) { if (held.isEmpty()) typed.clearText() }
    OutlinedSecureTextField(
        state = typed,
        // At once, not through a flow: Done right after typing must not lose it.
        inputTransformation = { vtt.connection = vtt.connection.copy(key = asCharSequence().toString()) },
        label = { Text("API key") },
        supportingText = { Text(if (kept.isEmpty()) "The relay's API key" else "$kept · type to replace") },
        modifier = Modifier.fillMaxWidth().testTag("conn-key"),
    )
}

/** A checkbox with its text. */
@Composable
internal fun Tick(text: String, on: Boolean, tag: String, onChange: (Boolean) -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Checkbox(checked = on, onCheckedChange = onChange, Modifier.testTag(tag))
        Text(text)
    }
}
