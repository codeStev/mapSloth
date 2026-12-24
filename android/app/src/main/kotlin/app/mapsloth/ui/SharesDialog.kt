package app.mapsloth.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedSecureTextField
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import app.mapsloth.bridge.NetworkShares
import app.mapsloth.bridge.Share
import kotlinx.coroutines.launch

/** *Network shares* (ADR-0117): where packs come from besides the tablet. */
@Composable
fun SharesDialog(shares: NetworkShares, importing: Boolean, onClose: () -> Unit) {
    val scope = rememberCoroutineScope()
    val ready = !importing && !shares.busy
    // Importing shows in the status line: the dialog is done once it starts.
    val import = { ask: suspend () -> Boolean ->
        scope.launch { if (ask()) onClose() }
        Unit
    }
    AlertDialog(
        onDismissRequest = onClose,
        title = { Text("Network shares") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(12.dp)) {
                Text(
                    "Packs on a Windows (SMB) share are read from there. Images you used stay on the tablet.",
                    style = MaterialTheme.typography.bodySmall,
                )
                shares.all.forEach { ShareRow(shares, it, ready) { import { shares.import(it) } } }
                NewShare(ready) { address, user, password -> import { shares.add(address, user, password) } }
                val note = if (shares.busy) "Looking for packs…" else shares.note
                note?.let { Text(it, Modifier.testTag("share-note")) }
            }
        },
        confirmButton = { TextButton(onClose, Modifier.testTag("shares-close")) { Text("Close") } },
    )
}

@Composable
private fun ShareRow(shares: NetworkShares, share: Share, ready: Boolean, onImport: () -> Unit) {
    val address = share.address.substringAfter("//")
    Row(
        Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Column(Modifier.weight(1f)) {
            Text(address)
            Text(
                share.user.ifEmpty { "Guest" },
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodySmall,
            )
        }
        OutlinedButton(onImport, Modifier.testTag("share-import:$address"), enabled = ready) { Text("Import") }
        TextButton({ shares.remove(share) }, Modifier.testTag("share-remove:$address"), enabled = ready) {
            Text("Remove")
        }
    }
}

@Composable
private fun NewShare(ready: Boolean, onAdd: (address: String, user: String, password: String) -> Unit) {
    var address by remember { mutableStateOf("") }
    var user by remember { mutableStateOf("") }
    // Not saveable: Android would write the password to disk.
    val password = remember { TextFieldState() }
    OutlinedTextField(
        value = address,
        onValueChange = { address = it },
        label = { Text("Address") },
        supportingText = { Text("Server, share and folder, like nas/maps/packs") },
        singleLine = true,
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
        modifier = Modifier.fillMaxWidth().testTag("share-address"),
    )
    OutlinedTextField(
        value = user,
        onValueChange = { user = it },
        label = { Text("User") },
        supportingText = { Text("Empty for a guest") },
        singleLine = true,
        modifier = Modifier.fillMaxWidth().testTag("share-user"),
    )
    OutlinedSecureTextField(
        state = password,
        label = { Text("Password") },
        modifier = Modifier.fillMaxWidth().testTag("share-password"),
    )
    OutlinedButton(
        onClick = { onAdd(address, user, password.text.toString()) },
        Modifier.testTag("share-add"),
        enabled = ready && address.isNotBlank(),
    ) {
        Text("Connect and import")
    }
}
