package app.mapsloth.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import app.mapsloth.bridge.Core
import app.mapsloth.ui.screen.MapScreen
import app.mapsloth.ui.screen.PrintScreen
import app.mapsloth.ui.screen.StartScreen

/** The start screen, or the open map (in print mode: its print). */
@Composable
fun App(core: Core) {
    var onMap by remember { mutableStateOf(false) }
    val print = core.print.view
    if (onMap && print?.active == true) {
        PrintScreen(core, print)
    } else if (onMap) {
        MapScreen(core, onBack = { onMap = false })
    } else {
        StartScreen(core, onOpen = { onMap = true })
    }
    // A map opened by answering a question (a restored copy) is shown.
    LaunchedEffect(core.opened) { if (core.opened > 0) onMap = true }
    Questions(core)
}
