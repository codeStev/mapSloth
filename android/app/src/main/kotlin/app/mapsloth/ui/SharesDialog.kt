package app.mapsloth.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedSecureTextField
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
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
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import app.mapsloth.bridge.KnownServer
import app.mapsloth.bridge.NetworkShares
import app.mapsloth.bridge.ShareEntry
import app.mapsloth.bridge.ShareFolder
import kotlinx.coroutines.launch

/** *Network shares* (ADR-0117, ADR-0129): where packs come from besides the tablet. */
@Composable
fun SharesDialog(shares: NetworkShares, importing: Boolean, onClose: () -> Unit) {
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

/**
 * A dialog with as much room as there is: all of a phone, a large card on a
 * tablet. The [content] gets everything below the one line of the bar.
 */
@Composable
private fun RoomyDialog(
    title: String,
    close: () -> Unit,
    onBack: (() -> Unit)?,
    actions: @Composable RowScope.() -> Unit,
    content: @Composable ColumnScope.() -> Unit,
) {
    val low = lowScreen()
    Dialog(close, DialogProperties(usePlatformDefaultWidth = false)) {
        Surface(
            if (low) Modifier.fillMaxSize() else Modifier.padding(32.dp).widthIn(max = 840.dp).fillMaxSize(),
            shape = RoundedCornerShape(if (low) 0.dp else 28.dp),
        ) {
            Column(Modifier.padding(horizontal = 16.dp, vertical = 4.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    if (onBack != null) {
                        IconButton(onBack, Modifier.testTag("share-up")) {
                            Icon(pathIcon(AppIcons.BACK), contentDescription = "Up")
                        }
                    }
                    Text(
                        title,
                        Modifier.weight(1f).padding(horizontal = 8.dp).testTag("shares-title"),
                        style = MaterialTheme.typography.titleMedium,
                        maxLines = 1,
                        // The end of a path says where one is.
                        overflow = TextOverflow.StartEllipsis,
                    )
                    TextButton(close, Modifier.testTag("shares-close")) { Text("Close") }
                    actions()
                }
                content()
            }
        }
    }
}

/** The servers known, and the fields for another one. */
@Composable
private fun ServersDialog(shares: NetworkShares, importing: Boolean, close: () -> Unit) {
    val scope = rememberCoroutineScope()
    RoomyDialog("Network shares", close, onBack = null, actions = {}) {
        Note(shares)
        Column(Modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
            shares.all.forEach { known ->
                ServerRow(
                    known,
                    ready = !shares.busy,
                    importing = importing,
                    onBrowse = { scope.launch { shares.browse(known.server) } },
                    // Importing shows in the status line: the dialog is done once it starts.
                    onRefresh = { scope.launch { if (shares.refresh(known)) close() } },
                    onRemove = { shares.remove(known) },
                )
            }
            NewServer(!shares.busy) { address, port, user, password ->
                scope.launch { shares.connect(address, port, user, password) }
            }
            Text(
                "Packs on a Windows (SMB) share are read from there. Images you used stay on the tablet.",
                style = MaterialTheme.typography.bodySmall,
            )
        }
    }
}

@Composable
private fun Note(shares: NetworkShares) {
    val note = if (shares.busy) "Asking the server…" else shares.note
    note?.let { Text(it, Modifier.testTag("share-note")) }
}

@Composable
private fun ServerRow(
    known: KnownServer,
    ready: Boolean,
    importing: Boolean,
    onBrowse: () -> Unit,
    onRefresh: () -> Unit,
    onRemove: () -> Unit,
) {
    val host = known.server.host
    Row(
        Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Column(Modifier.weight(1f)) {
            Text(host)
            Text(
                (listOf(known.server.user.ifEmpty { "Guest" }) + known.places).joinToString(" · "),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodySmall,
            )
        }
        OutlinedButton(onBrowse, Modifier.testTag("share-browse:$host"), enabled = ready) { Text("Browse") }
        if (known.places.isNotEmpty()) {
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

/** What is in [folder]: folders open with a tap, folders and packs are ticked for importing. */
@Composable
private fun FolderDialog(shares: NetworkShares, folder: ShareFolder, importing: Boolean, close: () -> Unit) {
    val scope = rememberCoroutineScope()
    val up = {
        if (folder.path.isEmpty()) shares.leave() else scope.launch { shares.up() }
        Unit
    }
    RoomyDialog(
        listOf(folder.server.host, folder.path).filter { it.isNotEmpty() }.joinToString("/"),
        close,
        up,
        actions = {
            val count = shares.picked.size
            Button(
                // Importing shows in the status line: the dialog is done once it starts.
                { scope.launch { if (shares.importPicked()) close() } },
                Modifier.testTag("share-import"),
                enabled = count > 0 && !shares.busy && !importing,
            ) { Text(if (count == 0) "Import" else "Import ($count)") }
        },
    ) {
        Note(shares)
        // Each folder shows from its top.
        key(folder.path) {
            LazyColumn(Modifier.weight(1f).testTag("share-entries")) {
                items(folder.entries, key = { it.path }) { entry ->
                    EntryRow(entry, entry.path in shares.picked, { shares.pick(entry.path) }) {
                        scope.launch { shares.browse(folder.server, entry.path) }
                    }
                }
                item {
                    Text(
                        if (folder.entries.isEmpty()) {
                            "This folder is empty."
                        } else {
                            "Tap a folder to open it. Tick packs, or folders to import all packs in them."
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
private fun EntryRow(entry: ShareEntry, ticked: Boolean, onTick: () -> Unit, onOpen: () -> Unit) {
    // A pack has nothing to open: all of its row ticks it.
    val row = when {
        entry.folder -> Modifier.clickable(onClick = onOpen)
        entry.pack -> Modifier.toggleable(ticked, role = Role.Checkbox) { onTick() }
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
            Checkbox(ticked, onCheckedChange = null, Modifier.padding(12.dp), enabled = entry.pack)
            // Other files show too, so a folder without packs doesn't look empty.
            Text(
                if (entry.pack) entry.name else "${entry.name} (no Dungeondraft pack)",
                Modifier.weight(1f),
                color = if (entry.pack) Color.Unspecified else MaterialTheme.colorScheme.outline,
            )
        }
    }
}
