package app.mapsloth.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import app.mapsloth.bridge.Core
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.VttRow
import uniffi.mapsloth_session.VttView

/** Sends the map into a running Foundry VTT world (ADR-0073, ADR-0076); [onCheck] shows what needs a look. */
@Composable
fun SendDialog(core: Core, onCheck: () -> Unit) {
    val vtt = core.vtt
    val view = vtt.view ?: return
    FormDialog(
        "Send to Foundry VTT",
        vtt::closeSend,
        confirm = {
            Button(
                onClick = core::sendToVtt,
                Modifier.testTag("send-confirm"),
                enabled = view.blocked.isEmpty(),
            ) { Text("Send") }
        },
        dismiss = {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Blocked(view.blocked)
                TextButton(vtt::closeSend) { Text("Cancel") }
            }
        },
        beside = {
            Fields(core)
            remember(view, core.exports.resolution) { vtt.summary() }?.let { summary ->
                summary.lines.forEach { Text(it, style = MaterialTheme.typography.bodySmall) }
                Issues(summary.issues.toInt(), "send-check", onCheck)
            }
            if (view.plan.isNotEmpty()) Text(view.plan, Modifier.testTag("send-plan"))
            if (view.note.isNotEmpty()) {
                Text(view.note, Modifier.testTag("send-note"), color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        },
    ) {
        // The first target is a file: that's the export dialog here.
        val targets = view.targets.drop(1)
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            Box(Modifier.weight(1f)) {
                OptionMenu(targets.getOrElse(vtt.target - 1) { "" }, targets, "send-target") { vtt.aim(it + 1) }
            }
            TextButton(vtt::openConnections, Modifier.testTag("send-connections")) { Text("Connections…") }
        }
        World(core, view)
        Where(core, view)
    }
}

/** Why the map can't be sent now, beside the button. */
@Composable
private fun Blocked(why: String) {
    if (why.isEmpty()) return
    Text(
        why,
        Modifier.widthIn(max = 260.dp).testTag("send-blocked"),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        style = MaterialTheme.typography.bodySmall,
    )
}

/** The world, and listing them again. */
@Composable
private fun World(core: Core, view: VttView) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        val shown = view.world?.let { view.worlds.getOrNull(it.toInt()) } ?: "Pick a world"
        Box(Modifier.weight(1f)) {
            OptionMenu(shown, view.worlds, "send-world", enabled = view.worlds.isNotEmpty()) {
                core.send(Intent.VttWorldPicked(it.toULong()))
            }
        }
        TextButton({ core.send(Intent.VttRefresh) }, Modifier.testTag("send-refresh"), enabled = !view.busy) {
            Text("Refresh")
        }
    }
}

/** The world's folders and scenes: where the map goes. */
@Composable
private fun Where(core: Core, view: VttView) {
    val vtt = core.vtt
    if (view.rows.isEmpty()) return
    Column(Modifier.fillMaxWidth().heightIn(max = 220.dp).verticalScroll(rememberScrollState())) {
        view.rows.forEachIndexed { i, row ->
            Place(row, picked = view.row == i.toULong()) {
                core.send(Intent.VttRowPicked(i.toULong(), vtt.form.sceneName))
            }
        }
    }
    val folder = vtt.folder
    if (folder == null) {
        TextButton({ vtt.folder = "" }, Modifier.testTag("send-new-folder"), enabled = view.world != null) {
            Text("New folder…")
        }
    } else {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedTextField(
                value = folder,
                onValueChange = { vtt.folder = it },
                label = { Text("New folder") },
                singleLine = true,
                modifier = Modifier.weight(1f).testTag("send-folder"),
            )
            OutlinedButton(
                onClick = { core.send(Intent.VttCreateFolder(folder)) },
                Modifier.testTag("send-create-folder"),
                enabled = folder.isNotBlank() && !view.busy,
            ) { Text("Create") }
        }
    }
}

@Composable
private fun Place(row: VttRow, picked: Boolean, onPick: () -> Unit) {
    val back = if (picked) MaterialTheme.colorScheme.secondaryContainer else Color.Transparent
    Row(
        Modifier.fillMaxWidth().background(back).clickable(onClick = onPick)
            .padding(start = 12.dp + 20.dp * row.depth, top = 10.dp, end = 12.dp, bottom = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(if (row.folder) "▸" else "•")
        Text(row.label, Modifier.weight(1f))
        Text(row.meta, color = MaterialTheme.colorScheme.primary)
    }
}

/** The scene's name and what Foundry does with it. */
@Composable
private fun Fields(core: Core) {
    val vtt = core.vtt
    val form = vtt.form
    OutlinedTextField(
        value = form.sceneName,
        onValueChange = { vtt.form = form.copy(sceneName = it) },
        label = { Text("Scene name") },
        singleLine = true,
        modifier = Modifier.fillMaxWidth().testTag("send-name"),
    )
    Tick("In the scene navigation", form.navigation, "send-navigation") { vtt.form = form.copy(navigation = it) }
    Tick("Activate for the players", form.activate, "send-activate") { vtt.form = form.copy(activate = it) }
    Tick("Start at the map's current view", form.startView, "send-start") { vtt.form = form.copy(startView = it) }
    val sizes = core.exports.resolutions.map { "$it px per cell" }
    val chosen = core.exports.resolution
    OptionMenu(sizes.getOrElse(chosen) { "" }, sizes, "send-resolution") { core.exports.chooseResolution(it) }
}
