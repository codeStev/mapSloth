package app.mapsloth.ui.screen

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import app.mapsloth.bridge.Core
import app.mapsloth.ui.THEME_COMMAND
import app.mapsloth.ui.VIEW
import uniffi.mapsloth_session.Intent

/** What the panel at the right shows instead of the inspector. */
enum class RightPanel { LEVELS, CHECKLIST, COLLECTION }

/**
 * What is open around the map, and the commands the session leaves to the
 * window (`Event.WindowCommand`): the menus, the palette and an attached
 * keyboard all run them here by name.
 */
class MapWindow(private val core: Core, private val onBack: () -> Unit) {
    var library by mutableStateOf(false)
    var right by mutableStateOf<RightPanel?>(null)
    var settings by mutableStateOf(false)
    var export by mutableStateOf(false)

    /** Whether the export dialog opens on all maps of the collection. */
    var exportAll = false
        private set

    /** Opens the export dialog, on [all] maps of the collection or on this one. */
    fun export(all: Boolean) {
        exportAll = all
        export = true
    }

    var creating by mutableStateOf(false)

    /** Whether the new map belongs to the collection: asked for in its panel. */
    var creatingInCollection = false
        private set

    /** Asks for a new map, [inCollection] for one of the open collection. */
    fun create(inCollection: Boolean) {
        creatingInCollection = inCollection
        creating = true
    }
    var commands by mutableStateOf(false)

    /** On a phone, where the tool's panel or the inspector lies over the map (ADR-0130): whether it shows. */
    var panel by mutableStateOf(false)

    private fun library(stamps: Boolean) {
        core.shelf.stampsTab = stamps
        library = true
    }

    private fun send(intent: Intent) {
        core.send(intent)
    }

    private val actions: Map<String, () -> Unit> = mapOf(
        "new-map" to { create(inCollection = false) },
        "open" to onBack,
        "save" to { send(Intent.SaveMap) },
        "save-as" to { send(Intent.SaveMapAs) },
        "export" to { export(all = false) },
        "print" to { core.print.enter() },
        "package" to { export(all = true) },
        "vtt-update" to { core.updateInVtt() },
        "vtt-connections" to { core.vtt.openConnections() },
        "pack-builder" to { core.buildingPack = true },
        "mods" to { core.showingMods = true },
        "check" to { right = RightPanel.CHECKLIST },
        "undo" to { send(Intent.Undo) },
        "redo" to { send(Intent.Redo) },
        "select-all" to { send(Intent.SelectAll) },
        "copy" to { send(Intent.Copy(false)) },
        "cut" to { send(Intent.Copy(true)) },
        "paste" to { send(Intent.Paste(core.hovered)) },
        "delete" to { send(Intent.Delete) },
        "fit" to { send(Intent.FitView) },
        "map-size" to { settings = true },
        "add-level" to { send(Intent.AddLevel(below = false)) },
        "add-level-below" to { send(Intent.AddLevel(below = true)) },
        "library-assets" to { library(stamps = false) },
        "library-stamps" to { library(stamps = true) },
        "commands" to { commands = true },
    ) + VIEW.associate { switch -> switch.tag to { core.show(switch.flip(core.switches)) } }

    /** Runs window command [name]; whether there is one. */
    fun run(name: String): Boolean {
        if (name.startsWith(THEME_COMMAND)) {
            core.look.choose(name.removePrefix(THEME_COMMAND))
            return true
        }
        val action = actions[name] ?: return false
        action()
        return true
    }
}
