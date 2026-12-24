package app.mapsloth.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import app.mapsloth.bridge.Core
import kotlinx.coroutines.delay
import uniffi.mapsloth_session.CheckRow
import uniffi.mapsloth_session.CheckState
import uniffi.mapsloth_session.Intent

/** How often the list looks whether the map changed, as the desktop's. */
private const val INTERVAL_MILLIS = 1500L

/**
 * "Ready for the VTT?": what an export needs on every level, beside the
 * map, so Show can point at things on it (ADR-0059).
 */
@Composable
fun ChecklistPanel(core: Core, onClose: () -> Unit, modifier: Modifier = Modifier) {
    LaunchedEffect(core) {
        core.send(Intent.Check(force = true))
        while (true) {
            delay(INTERVAL_MILLIS)
            core.send(Intent.Check(force = false))
        }
    }
    Column(
        modifier.background(MaterialTheme.colorScheme.surface).verticalScroll(rememberScrollState()).padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text("Ready for the VTT?", Modifier.weight(1f), style = MaterialTheme.typography.titleLarge)
            TextButton(onClick = onClose, Modifier.testTag("checklist-close")) { Text("Close") }
        }
        core.checklist?.rows.orEmpty().forEachIndexed { i, row ->
            Item(row) { core.send(Intent.CheckAction(i.toULong())) }
        }
    }
}

@Composable
private fun Item(row: CheckRow, onAction: () -> Unit) {
    Row(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(10.dp).background(color(row.state), CircleShape))
        Column(Modifier.weight(1f)) {
            Text(row.title)
            if (row.detail.isNotEmpty()) {
                Text(
                    row.detail,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    style = MaterialTheme.typography.bodySmall,
                )
            }
        }
        if (row.action.isNotEmpty()) {
            OutlinedButton(onClick = onAction, Modifier.testTag("check:${row.action}")) { Text(row.action) }
        }
    }
}

@Composable
private fun color(state: CheckState): Color = when (state) {
    CheckState.OK -> MaterialTheme.colorScheme.primary
    CheckState.WARN -> MaterialTheme.colorScheme.error
    CheckState.NOTE -> MaterialTheme.colorScheme.onSurfaceVariant
}
