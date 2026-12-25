package app.mapsloth.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedSecureTextField
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import app.mapsloth.bridge.KnownServer
import app.mapsloth.bridge.NetworkShares
import app.mapsloth.bridge.ShareEntry
import app.mapsloth.bridge.ShareFolder
import app.mapsloth.bridge.Sought
import kotlinx.coroutines.launch
import uniffi.mapsloth_session.ImportView

/** *Network shares* (ADR-0117, ADR-0129): where packs, and mods (ADR-0135), come from besides the tablet. */
@Composable
fun SharesDialog(shares: NetworkShares, importing: ImportView?, onClose: () -> Unit) {
    val close = {
        shares.leave()
        onClose()
    }
    val folder = shares.shown
    if (folder == null) {
        ServersDialog(shares, importing, close)
    } else {
        FolderDialog(shares, folder, importing, close)
    }
}

/** The servers known, and the fields for another one. */
@Composable
private fun ServersDialog(shares: NetworkShares, importing: ImportView?, close: () -> Unit) {
    val scope = rememberCoroutineScope()
    RoomyDialog("Network shares", "shares-close", close) {
        importing?.let { ImportProgress(it) }
        Note(shares)
        Column(Modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
            shares.all.forEach { known ->
                ServerRow(
                    known,
                    ready = !shares.busy,
                    packs = shares.sought == Sought.PACKS,
                    importing = importing != null,
                    onBrowse = { scope.launch { shares.browse(known.server) } },
                    // The library shows how far it is: the dialog is done once it starts.
                    onRefresh = { scope.launch { if (shares.refresh(known)) close() } },
                    onRemove = { shares.remove(known) },
                )
            }
            NewServer(!shares.busy) { address, port, user, password ->
                scope.launch { shares.connect(address, port, user, password) }
            }
            Text(
                when (shares.sought) {
                    Sought.PACKS ->
                        "Packs on a Windows (SMB) share are read from there. Images you used stay on the tablet."
                    Sought.MODS -> "Mods on a Windows (SMB) share are copied to this device."
                },
                style = MaterialTheme.typography.bodySmall,
            )
        }
    }
}

@Composable
private fun Note(shares: NetworkShares) {
    val note = shares.note ?: if (shares.busy) "Asking the server…" else return
    Text(note, Modifier.testTag("share-note"))
    if (shares.busy) LinearProgressIndicator(Modifier.fillMaxWidth())
}

@Composable
private fun ServerRow(
    known: KnownServer,
    ready: Boolean,
    packs: Boolean,
    importing: Boolean,
    onBrowse: () -> Unit,
    onRefresh: () -> Unit,
    onRemove: () -> Unit,
) {
    val host = known.server.host
    // What was imported from there: packs only, mods are copied.
    val places = if (packs) known.places else emptyList()
    Row(
        Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Column(Modifier.weight(1f)) {
            Text(host)
            Text(
                (listOf(known.server.user.ifEmpty { "Guest" }) + places).joinToString(" · "),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodySmall,
            )
        }
        OutlinedButton(onBrowse, Modifier.testTag("share-browse:$host"), enabled = ready) { Text("Browse") }
        if (places.isNotEmpty()) {
            TextButton(onRefresh, Modifier.testTag("share-refresh:$host"), enabled = ready && !importing) {
                Text("Refresh")
            }
        }
        TextButton(onRemove, Modifier.testTag("share-remove:$host"), enabled = ready) { Text("Remove") }
    }
}

@Composable
private fun NewServer(
    ready: Boolean,
    onConnect: (address: String, port: String, user: String, password: String) -> Unit,
) {
    var address by remember { mutableStateOf("") }
    var port by remember { mutableStateOf("") }
    var user by remember { mutableStateOf("") }
    // Not saveable: Android would write the password to disk.
    val password = remember { TextFieldState() }
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        OutlinedTextField(
            value = address,
            onValueChange = { address = it },
            label = { Text("Server") },
            supportingText = { Text("Name or IP address") },
            singleLine = true,
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
            modifier = Modifier.weight(1f).testTag("share-address"),
        )
        OutlinedTextField(
            value = port,
            onValueChange = { typed -> port = typed.filter(Char::isDigit) },
            label = { Text("Port") },
            supportingText = { Text("Empty: 445") },
            singleLine = true,
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
            modifier = Modifier.width(120.dp).testTag("share-port"),
        )
    }
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        OutlinedTextField(
            value = user,
            onValueChange = { user = it },
            label = { Text("User") },
            supportingText = { Text("Empty for a guest") },
            singleLine = true,
            modifier = Modifier.weight(1f).testTag("share-user"),
        )
        OutlinedSecureTextField(
            state = password,
            label = { Text("Password") },
            modifier = Modifier.weight(1f).testTag("share-password"),
        )
    }
    OutlinedButton(
        onClick = { onConnect(address, port, user, password.text.toString()) },
        Modifier.testTag("share-connect"),
        enabled = ready && address.isNotBlank(),
    ) {
        Text("Connect")
    }
}

/** What is in [folder]: folders open with a tap, folders and packs (or mods) are ticked for importing. */
@Composable
private fun FolderDialog(shares: NetworkShares, folder: ShareFolder, importing: ImportView?, close: () -> Unit) {
    val scope = rememberCoroutineScope()
    val sought = shares.sought
    val verb = if (sought == Sought.MODS) "Install" else "Import"
    val up = {
        if (folder.path.isEmpty()) shares.leave() else scope.launch { shares.up() }
        Unit
    }
    RoomyDialog(
        listOf(folder.server.host, folder.path).filter { it.isNotEmpty() }.joinToString("/"),
        "shares-close",
        close,
        up,
        actions = {
            val count = shares.picked.size
            Button(
                // The library shows how far it is: the dialog is done once it starts.
                { scope.launch { if (shares.importPicked()) close() } },
                Modifier.testTag("share-import"),
                enabled = count > 0 && !shares.busy && importing == null,
            ) { Text(if (count == 0) verb else "$verb ($count)") }
        },
    ) {
        importing?.let { ImportProgress(it) }
        Note(shares)
        // Each folder shows from its top.
        key(folder.path) {
            LazyColumn(Modifier.weight(1f).testTag("share-entries")) {
                items(folder.entries, key = { it.path }) { entry ->
                    EntryRow(entry, sought, entry.path in shares.picked, { shares.pick(entry.path) }) {
                        scope.launch { shares.browse(folder.server, entry.path) }
                    }
                }
                item {
                    Text(
                        if (folder.entries.isEmpty()) {
                            "This folder is empty."
                        } else {
                            "Tap a folder to open it. Tick ${sought.word}s, or folders for all ${sought.word}s in them."
                        },
                        Modifier.padding(12.dp),
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
            }
        }
    }
}

@Composable
private fun EntryRow(entry: ShareEntry, sought: Sought, ticked: Boolean, onTick: () -> Unit, onOpen: () -> Unit) {
    val fits = sought.takes(entry)
    // A file has nothing to open: all of its row ticks it.
    val row = when {
        entry.folder -> Modifier.clickable(onClick = onOpen)
        fits -> Modifier.toggleable(ticked, role = Role.Checkbox) { onTick() }
        else -> Modifier
    }
    Row(
        Modifier.fillMaxWidth().heightIn(min = 48.dp).testTag("share-entry:${entry.path}").then(row),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (entry.folder) {
            Checkbox(
                ticked,
                { onTick() },
                Modifier.testTag("share-tick:${entry.path}")
                    .semantics { contentDescription = "Import all of ${entry.name}" },
            )
            Text(entry.name, Modifier.weight(1f))
            Text("›", Modifier.padding(horizontal = 12.dp))
        } else {
            Checkbox(ticked, onCheckedChange = null, Modifier.padding(12.dp), enabled = fits)
            // Other files show too, so a folder without any doesn't look empty.
            Text(
                if (fits) entry.name else "${entry.name} (no ${sought.word})",
                Modifier.weight(1f),
                color = if (fits) Color.Unspecified else MaterialTheme.colorScheme.outline,
            )
        }
    }
}
