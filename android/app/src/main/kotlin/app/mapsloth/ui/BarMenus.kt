package app.mapsloth.ui

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import app.mapsloth.bridge.Core
import uniffi.mapsloth_session.ViewSwitches

/** A switch of the View menu: its tag and label, its state, itself flipped. */
class ViewSwitch(
    val tag: String,
    val label: String,
    val on: (ViewSwitches) -> Boolean,
    val flip: (ViewSwitches) -> ViewSwitches,
)

/** The desktop's View menu; the tags are the commands' ids. */
val VIEW = listOf(
    ViewSwitch("light-preview", "Light preview", { it.lightPreview }) { it.copy(lightPreview = !it.lightPreview) },
    ViewSwitch("levels-below", "Levels below", { it.levelsBelow }) { it.copy(levelsBelow = !it.levelsBelow) },
    ViewSwitch("vision-preview", "Vision preview", { it.visionPreview }) { it.copy(visionPreview = !it.visionPreview) },
    ViewSwitch("editor-marks", "Editor marks", { it.editorMarks }) { it.copy(editorMarks = !it.editorMarks) },
    ViewSwitch("legend", "Legend", { it.legend }) { it.copy(legend = !it.legend) },
    ViewSwitch("wall-check", "Wall check", { it.wallCheck }) { it.copy(wallCheck = !it.wallCheck) },
    ViewSwitch("snap-objects", "Snap to objects", { it.snapObjects }) { it.copy(snapObjects = !it.snapObjects) },
)

/** What the map shows, and the theme. */
@Composable
fun ViewMenu(core: Core) {
    var open by remember { mutableStateOf(false) }
    Box {
        TextButton(onClick = { open = true }, Modifier.testTag("view")) { Text("View") }
        ViewEntries(core, open) { open = false }
    }
}

/** The View menu's entries, while it is [open]; it stays open while they are changed. */
@Composable
private fun ViewEntries(core: Core, open: Boolean, onClose: () -> Unit) {
    DropdownMenu(expanded = open, onDismissRequest = onClose) {
        for (switch in VIEW) {
            DropdownMenuItem(
                text = { Text(switch.label) },
                onClick = { core.show(switch.flip(core.switches)) },
                modifier = Modifier.testTag(switch.tag),
                trailingIcon = { Switch(checked = switch.on(core.switches), onCheckedChange = null) },
            )
        }
        HorizontalDivider()
        DropdownMenuItem(
            text = { Text("Only the pen draws") },
            onClick = { core.touch.drawWithPenOnly(!core.touch.penOnly) },
            modifier = Modifier.testTag("pen-only"),
            trailingIcon = { Switch(checked = core.touch.penOnly, onCheckedChange = null) },
        )
        HorizontalDivider()
        for (theme in core.look.themes) {
            DropdownMenuItem(
                text = { Text(theme.name) },
                onClick = { core.look.choose(theme.id) },
                modifier = Modifier.testTag("theme:${theme.id}"),
                trailingIcon = { RadioButton(selected = theme.chosen, onClick = null) },
            )
        }
        for (problem in core.look.problems) {
            Text(
                problem,
                Modifier.testTag("theme-problem").widthIn(max = 280.dp).padding(horizontal = 12.dp, vertical = 4.dp),
                color = MaterialTheme.colorScheme.error,
                style = MaterialTheme.typography.bodySmall,
            )
        }
    }
}

/** [MoreMenu] with the View menu as its first entry, for a bar without room for both (ADR-0130). */
@Composable
fun MoreAndViewMenu(core: Core, groups: List<MenuGroup>) {
    var view by remember { mutableStateOf(false) }
    Box {
        MoreMenu(listOf(MenuGroup(null, listOf(MenuEntry("view", "View…") { view = true }))) + groups)
        ViewEntries(core, view) { view = false }
    }
}

/** Entries of a menu that belong together, under [title] (none: no heading). */
class MenuGroup(val title: String?, val entries: List<MenuEntry>)

/** An entry of a menu, or a button. */
class MenuEntry(val tag: String, val label: String, val enabled: Boolean = true, val onClick: () -> Unit)

/** What the bar has no room for, behind the three dots. */
@Composable
fun MoreMenu(groups: List<MenuGroup>) {
    var open by remember { mutableStateOf(false) }
    Box {
        NamedIconButton("More", AppIcons.MORE, { open = true }, Modifier.testTag("more"))
        MenuGroups(groups, open) { open = false }
    }
}

/** The menu with [entries], while it is [open]. */
@Composable
internal fun MenuEntries(entries: List<MenuEntry>, open: Boolean, onClose: () -> Unit) =
    MenuGroups(listOf(MenuGroup(null, entries)), open, onClose)

/** The menu with [groups], each under its heading, while it is [open]. */
@Composable
private fun MenuGroups(groups: List<MenuGroup>, open: Boolean, onClose: () -> Unit) {
    // Opens at its top, whatever was scrolled to before.
    val scroll = rememberScrollState()
    LaunchedEffect(open) { if (open) scroll.scrollTo(0) }
    DropdownMenu(expanded = open, onDismissRequest = onClose, scrollState = scroll) {
        for (group in groups) {
            group.title?.let { title ->
                HorizontalDivider()
                Text(
                    title,
                    Modifier.padding(start = 12.dp, top = 8.dp).testTag("menu:$title"),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    style = MaterialTheme.typography.labelMedium,
                )
            }
            Entries(group.entries, onClose)
        }
    }
}

@Composable
private fun Entries(entries: List<MenuEntry>, onClose: () -> Unit) {
    for (entry in entries) {
        DropdownMenuItem(
            text = { Text(entry.label) },
            onClick = {
                onClose()
                entry.onClick()
            },
            modifier = Modifier.testTag(entry.tag),
            enabled = entry.enabled,
        )
    }
}
