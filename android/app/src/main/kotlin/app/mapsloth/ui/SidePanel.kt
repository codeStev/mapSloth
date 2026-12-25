package app.mapsloth.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import app.mapsloth.bridge.Core
import uniffi.mapsloth_session.Intent

/**
 * A scrolling panel beside the map called [title], with a *Close* button
 * (tagged [closeTag]). A field being typed in applies first, to what it
 * belongs to: before the panel closes and before an intent [content]
 * sends with what it is given.
 */
@Composable
fun SidePanel(
    core: Core,
    title: String,
    closeTag: String,
    onClose: () -> Unit,
    modifier: Modifier = Modifier,
    content: @Composable (send: (Intent) -> Unit) -> Unit,
) {
    val focus = LocalFocusManager.current
    Column(
        modifier.background(MaterialTheme.colorScheme.surface).imePadding()
            .verticalScroll(rememberScrollState()).padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(title, Modifier.weight(1f), style = MaterialTheme.typography.titleLarge)
            TextButton(
                onClick = {
                    focus.clearFocus()
                    onClose()
                },
                Modifier.testTag(closeTag),
            ) { Text("Close") }
        }
        content {
            focus.clearFocus()
            core.send(it)
        }
    }
}
