package app.mapsloth.ui.screen

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import app.mapsloth.bridge.Core
import app.mapsloth.ui.PrintPanel
import app.mapsloth.ui.PrintPreviewArea
import uniffi.mapsloth_android.PrintView

/** Print mode (ADR-0093): the settings at the left, the preview beside them. */
@Composable
fun PrintScreen(core: Core, view: PrintView) {
    BackHandler { core.print.leave() }
    Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background).systemBarsPadding().imePadding()) {
        Row(Modifier.weight(1f)) {
            PrintPanel(core, view, Modifier.width(380.dp).fillMaxHeight().testTag("print-panel"))
            PrintPreviewArea(core.print, view, Modifier.weight(1f).fillMaxHeight())
        }
        Text(
            core.status,
            Modifier.testTag("status").fillMaxWidth().background(MaterialTheme.colorScheme.surface)
                .padding(horizontal = 16.dp, vertical = 8.dp),
            style = MaterialTheme.typography.bodySmall,
            maxLines = 1,
        )
    }
}
