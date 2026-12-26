package app.mapsloth.ui.screen

import app.mapsloth.bridge.Core
import app.mapsloth.ui.MenuEntry
import uniffi.mapsloth_session.Command
import uniffi.mapsloth_session.CommandGroup
import uniffi.mapsloth_session.Intent

/** Command [id] of the registry as a menu entry. */
private fun entry(core: Core, tag: String, id: String): MenuEntry? =
    core.commands.firstOrNull { it.id == id }?.let { command: Command ->
        MenuEntry(tag, command.label, command.enabled) { core.send(Intent.RunCommand(command.id)) }
    }

/** What the bar has no room for. */
internal fun more(core: Core, window: MapWindow): List<MenuEntry> = listOfNotNull(
    MenuEntry("commands", "Find a command…") { window.commands = true },
    entry(core, "save-as", "save-as"),
    MenuEntry("collection-panel", "Map collection…") { window.right = RightPanel.COLLECTION },
    entry(core, "pack-builder", "pack-builder"),
    MenuEntry("send", "Send to Foundry VTT…") { core.vtt.openSend() },
    entry(core, "send-update", "vtt-update"),
    entry(core, "connections", "vtt-connections"),
    MenuEntry("print", "Print…") { core.print.enter() },
    MenuEntry("map-settings", "Map settings…") { window.settings = true },
    entry(core, "checklist", "check"),
    entry(core, "mods", "mods"),
) + core.commands.filter { it.group == CommandGroup.MODS }.map { command ->
    MenuEntry(command.id, command.label) { core.send(Intent.RunCommand(command.id)) }
}

/** What a phone's bar has no room for besides (ADR-0130). */
internal fun moreOnPhone(core: Core, window: MapWindow): List<MenuEntry> = listOf(
    MenuEntry("save", "Save") { core.send(Intent.SaveMap) },
    MenuEntry("export", "Export…") { window.export(all = false) },
) + more(core, window)
