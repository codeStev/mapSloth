package app.mapsloth.ui.screen

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import app.mapsloth.bridge.Core
import app.mapsloth.ui.ActivityChip
import app.mapsloth.ui.PrintActions
import app.mapsloth.ui.PrintPanel
import app.mapsloth.ui.PrintPreviewArea
import app.mapsloth.ui.lowScreen
import uniffi.mapsloth_android.PrintView

/** Print mode (ADR-0093): the settings at the left, the preview beside them. */
@Composable
fun PrintScreen(core: Core, view: PrintView) {
    BackHandler { core.print.leave() }
    Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background).systemBarsPadding().imePadding()) {
        if (lowScreen()) {
            FoldingSettings(core, view, Modifier.weight(1f))
        } else {
            Row(Modifier.weight(1f)) {
                PrintPanel(core, view, Modifier.width(380.dp).fillMaxHeight().testTag("print-panel"))
                PrintPreviewArea(core.print, view, Modifier.weight(1f).fillMaxHeight())
            }
        }
        Row(
            Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.surface).padding(horizontal = 16.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                core.status,
                Modifier.testTag("status").weight(1f).padding(vertical = if (lowScreen()) 2.dp else 8.dp),
                style = MaterialTheme.typography.bodySmall,
                maxLines = 1,
            )
            ActivityChip(core)
        }
    }
}

/** On a phone (ADR-0130): the actions in a bar, the settings beside the preview only while they are open. */
@Composable
private fun FoldingSettings(core: Core, view: PrintView, modifier: Modifier) {
    var open by remember { mutableStateOf(false) }
    BackHandler(enabled = open) { open = false }
    Row(
        Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.surface).padding(horizontal = 8.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        FilledTonalButton({ open = !open }, Modifier.testTag("print-settings")) {
            Text(if (open) "Close settings" else "Settings")
        }
        PrintActions(core.print, view)
    }
    Row(modifier) {
        if (open) PrintPanel(core, view, Modifier.width(360.dp).fillMaxHeight().testTag("print-panel"))
        PrintPreviewArea(core.print, view, Modifier.weight(1f).fillMaxHeight())
    }
    // The open settings tell it themselves.
    if (!open && view.error.isNotEmpty()) {
        Text(
            view.error,
            Modifier.padding(horizontal = 16.dp).testTag("print-error"),
            color = MaterialTheme.colorScheme.error,
        )
    }
}
