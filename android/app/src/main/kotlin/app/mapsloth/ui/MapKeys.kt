package app.mapsloth.ui

import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEvent
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.isCtrlPressed
import androidx.compose.ui.input.key.isShiftPressed
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.key.utf16CodePoint
import app.mapsloth.bridge.Core
import uniffi.mapsloth_session.Arrange
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.Point
import uniffi.mapsloth_session.ToolKey

/** With Ctrl: the window command run, and the one with Shift too. */
private val CTRL: Map<Key, Pair<String?, String?>> = mapOf(
    Key.Z to ("undo" to "redo"),
    Key.Y to ("redo" to "redo"),
    Key.S to ("save" to "save-as"),
    Key.O to ("open" to "open"),
    Key.N to ("new-map" to "new-map"),
    Key.U to (null to "vtt-update"),
    Key.K to ("commands" to "commands"),
    Key.P to ("print" to "print"),
    Key.A to ("select-all" to "select-all"),
    Key.C to ("copy" to "copy"),
    Key.X to ("cut" to "cut"),
    Key.V to ("paste" to "paste"),
)

/** Characters that run a window command (unless they are a tool's). */
private val COMMANDS = mapOf('v' to "vision-preview", 'h' to "editor-marks", 'f' to "fit")

private const val TURN = 15.0
private const val GROW = 1.1
private const val LIGHT_SHRINK = 0.8
private const val LIGHT_GROW = 1.25

/** Characters that change the selection. */
private val EDITS: Map<Char, Intent> = mapOf(
    'o' to Intent.ToggleSelected,
    'r' to Intent.Rotate(TURN),
    'R' to Intent.Rotate(-TURN),
    '+' to Intent.Scale(GROW),
    '=' to Intent.Scale(GROW),
    '-' to Intent.Scale(1 / GROW),
)

/** Brackets: the tool's (the brush size), else the selected light's radius. */
private val BRACKETS = mapOf('[' to LIGHT_SHRINK, ']' to LIGHT_GROW)

/** The arrow keys' directions. */
private val ARROWS = mapOf(
    Key.DirectionLeft to Point(-1.0, 0.0),
    Key.DirectionRight to Point(1.0, 0.0),
    Key.DirectionUp to Point(0.0, -1.0),
    Key.DirectionDown to Point(0.0, 1.0),
)

/** How far an arrow key moves the selection, in cells; with Shift. */
private const val STEP = 0.5
private const val FINE_STEP = 0.1

/** The keys without a character. */
private fun named(key: Key, shift: Boolean): Intent? {
    ARROWS[key]?.let {
        val step = if (shift) FINE_STEP else STEP
        return Intent.Nudge(Point(it.x * step, it.y * step))
    }
    return when (key) {
        Key.Enter, Key.NumPadEnter -> Intent.ToolKey(ToolKey.Enter)
        Key.Escape -> Intent.Cancel
        Key.Delete, Key.Backspace -> Intent.Delete
        Key.PageDown -> Intent.Arrange(if (shift) Arrange.TO_BACK else Arrange.BACKWARD)
        Key.PageUp -> Intent.Arrange(if (shift) Arrange.TO_FRONT else Arrange.FORWARD)
        else -> null
    }
}

/** A character: the tool it switches to first, as on the desktop. */
private fun character(core: Core, char: Char, run: (String) -> Unit): Boolean {
    if (char.code < ' '.code) return false
    if (core.send(Intent.ToolShortcut(char.toString()))) return true
    val command = COMMANDS[char]
    val edit = EDITS[char]
    val light = BRACKETS[char]
    when {
        command != null -> run(command)
        edit != null -> core.send(edit)
        light != null ->
            if (!core.send(Intent.ToolKey(ToolKey.Char(char.toString())))) core.send(Intent.ResizeLight(light))
        char == 'g' -> core.nextSnap()
        else -> return false
    }
    return true
}

/**
 * A key pressed on an attached keyboard: the desktop's shortcuts. [run]
 * runs a window command. Whether it was one. Only those with Ctrl count
 * while something else has the focus ([onMap] is false).
 */
fun mapKey(core: Core, event: KeyEvent, onMap: Boolean, run: (String) -> Unit): Boolean = when {
    event.type != KeyEventType.KeyDown -> false
    event.isCtrlPressed -> {
        val (plain, shifted) = CTRL[event.key] ?: (null to null)
        val command = if (event.isShiftPressed) shifted else plain
        command?.let(run) != null
    }
    onMap -> {
        val intent = named(event.key, event.isShiftPressed)
        intent?.let { core.send(it) }
        intent != null || character(core, event.utf16CodePoint.toChar(), run)
    }
    else -> false
}

/**
 * The map screen, hearing the keys of an attached keyboard: it has the
 * focus whenever nothing in it (a text field) does. Esc comes back to it.
 */
@Composable
fun MapKeys(
    core: Core,
    run: (String) -> Unit,
    modifier: Modifier = Modifier,
    content: @Composable ColumnScope.() -> Unit,
) {
    val map = remember { FocusRequester() }
    var onMap by remember { mutableStateOf(false) }
    var inside by remember { mutableStateOf(false) }
    LaunchedEffect(inside) { if (!inside) map.requestFocus() }
    Column(
        modifier.focusRequester(map)
            .onFocusChanged {
                onMap = it.isFocused
                inside = it.hasFocus
            }
            .onKeyEvent {
                if (!onMap && it.key == Key.Escape && it.type == KeyEventType.KeyDown) {
                    map.requestFocus()
                } else {
                    mapKey(core, it, onMap, run)
                }
            }
            .focusable(),
        content = content,
    )
}
