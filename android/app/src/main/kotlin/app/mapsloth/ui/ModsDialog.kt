package app.mapsloth.ui

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts.OpenMultipleDocuments
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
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
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import app.mapsloth.bridge.Core
import app.mapsloth.bridge.Sought
import kotlinx.coroutines.launch
import uniffi.mapsloth_session.Answer
import uniffi.mapsloth_session.Event
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.ModRow

/** The mods (ADR-0134): installing, switching on and off, removing. */
@Composable
fun ModsDialog(core: Core) {
    RoomyDialog(
        "Mods",
        "mods-close",
        { core.showingMods = false },
        actions = { InstallMenu(core) },
    ) {
        LazyColumn(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            item {
                Faint(
                    "Mods add tools, commands and map formats. They run on their own, without access to your files " +
                        "or the internet, and may only do what is listed.",
                )
            }
            if (core.mods.isEmpty()) {
                item {
                    Text(
                        "No mods installed. A mod is a .slothmod file.",
                        Modifier.padding(vertical = 16.dp),
                    )
                }
            }
            items(core.mods, key = { it.id }) { ModCard(core, it) }
            item {
                Faint("Installed mods are copied to Documents/MapSloth/${core.modsFolder.relativeTo(core.folder)}.")
            }
        }
    }
}

/** The ways to install mods, as the library's for packs; each mod is asked about then. */
@Composable
private fun InstallMenu(core: Core) {
    val scope = rememberCoroutineScope()
    val picker = rememberLauncherForActivityResult(OpenMultipleDocuments()) { uris ->
        scope.launch { core.modPicker.pick(uris.map { it.toString() }) }
    }
    var open by remember { mutableStateOf(false) }
    var sharing by remember { mutableStateOf(false) }
    if (sharing) SharesDialog(core.shares, importing = null) { sharing = false }
    val entries = listOf(
        MenuEntry(tag = "install-mod", "From Documents/MapSloth…") { core.send(Intent.InstallMod) },
        // Mods have no type of their own: all files show.
        MenuEntry("choose-mods", "Choose mods…") { picker.launch(arrayOf("*/*")) },
        MenuEntry("mods-share", "Network share…") {
            core.shares.seek(Sought.MODS)
            sharing = true
        },
    )
    Box {
        Button({ open = true }, Modifier.testTag("install-mods")) { Text("Install mods ▾") }
        MenuEntries(entries, open) { open = false }
    }
}

@Composable
private fun ModCard(core: Core, mod: ModRow) {
    var logShown by remember { mutableStateOf(false) }
    Card(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Switch(
                    checked = mod.on,
                    onCheckedChange = { core.send(Intent.SwitchMod(mod.id, it)) },
                    Modifier.testTag("mod-on:${mod.id}"),
                )
                Column(Modifier.weight(1f)) {
                    Text(mod.name, style = MaterialTheme.typography.titleSmall)
                    Faint(mod.by)
                }
                if (mod.log.isNotEmpty()) {
                    TextButton({ logShown = !logShown }, Modifier.testTag("mod-log:${mod.id}")) {
                        Text(if (logShown) "Hide log" else "Log")
                    }
                }
                TextButton({ core.send(Intent.RemoveMod(mod.id)) }, Modifier.testTag("mod-remove:${mod.id}")) {
                    Text("Remove")
                }
            }
            if (mod.description.isNotEmpty()) Text(mod.description, style = MaterialTheme.typography.bodyMedium)
            Faint("May: ${mod.may}")
            if (mod.problem.isNotEmpty()) {
                Text(
                    mod.problem,
                    Modifier.testTag("mod-problem:${mod.id}"),
                    color = MaterialTheme.colorScheme.error,
                    style = MaterialTheme.typography.bodySmall,
                )
            }
            if (logShown) {
                Text(mod.log, fontFamily = FontFamily.Monospace, style = MaterialTheme.typography.bodySmall)
            }
        }
    }
}

@Composable
private fun Faint(text: String) {
    Text(text, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
}

/** Asks whether a mod may be installed and do what it wants. */
@Composable
internal fun InstallModQuestion(core: Core, question: Event.AskInstallMod) {
    AlertDialog(
        onDismissRequest = { core.answer(Answer.InstallMod(false)) },
        title = { Text("Install this mod?") },
        text = {
            val replaces = question.replaces?.let { "\n\nIt takes the place of version $it." }.orEmpty()
            Text(
                "${question.name}, version ${question.by}\n${question.description}\n\nIt may:\n" +
                    question.may.joinToString("\n") { "• $it" } + replaces,
            )
        },
        confirmButton = {
            TextButton({ core.answer(Answer.InstallMod(true)) }, Modifier.testTag("install-mod-yes")) {
                Text("Install")
            }
        },
        dismissButton = {
            TextButton({ core.answer(Answer.InstallMod(false)) }) { Text("Cancel") }
        },
    )
}
