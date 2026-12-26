package app.mapsloth.ui.screen

import app.mapsloth.bridge.Core
import app.mapsloth.ui.MenuEntry
import app.mapsloth.ui.MenuGroup
import uniffi.mapsloth_session.Command
import uniffi.mapsloth_session.CommandGroup
import uniffi.mapsloth_session.Intent

/** Command [id] of the registry as a menu entry. */
private fun entry(core: Core, tag: String, id: String): MenuEntry? =
    core.commands.firstOrNull { it.id == id }?.let { command: Command ->
        MenuEntry(tag, command.label, command.enabled) { core.send(Intent.RunCommand(command.id)) }
    }

/** What the bar has no room for, in groups; [saving] and exporting too where the bar lacks their buttons. */
internal fun more(core: Core, window: MapWindow, saving: Boolean = false): List<MenuGroup> = listOf(
    MenuGroup(null, listOf(MenuEntry("commands", "Find a command…") { window.commands = true })),
    MenuGroup("File", files(core, window, saving)),
    MenuGroup(
        "Map",
        listOfNotNull(
            MenuEntry("map-settings", "Map settings…") { window.settings = true },
            MenuEntry("collection-panel", "Map collection…") { window.right = RightPanel.COLLECTION },
            entry(core, "checklist", "check"),
        ),
    ),
    MenuGroup(
        "Foundry VTT",
        listOfNotNull(
            MenuEntry("send", "Send to Foundry VTT…") { core.vtt.openSend() },
            entry(core, "send-update", "vtt-update"),
            entry(core, "connections", "vtt-connections"),
        ),
    ),
    MenuGroup("Mods", mods(core)),
)

/** What a phone's bar has no room for besides (ADR-0130). */
internal fun moreOnPhone(core: Core, window: MapWindow): List<MenuGroup> = more(core, window, saving = true)

private fun files(core: Core, window: MapWindow, saving: Boolean) = listOfNotNull(
    MenuEntry("save", "Save") { core.send(Intent.SaveMap) }.takeIf { saving },
    entry(core, "save-as", "save-as"),
    MenuEntry("export", "Export…") { window.export(all = false) }.takeIf { saving },
    MenuEntry("print", "Print…") { core.print.enter() },
    entry(core, "pack-builder", "pack-builder"),
)

private fun mods(core: Core) = listOfNotNull(entry(core, "mods", "mods")) +
    core.commands.filter { it.group == CommandGroup.MODS }.map { command ->
        MenuEntry(command.id, command.label) { core.send(Intent.RunCommand(command.id)) }
    }
