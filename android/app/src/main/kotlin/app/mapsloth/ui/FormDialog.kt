package app.mapsloth.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/**
 * A dialog to fill in: [content], then what belongs [beside] it. On a
 * tablet a card with both below each other; on a phone (ADR-0130) the
 * whole screen, both side by side and the buttons in the title's line.
 */
@Composable
internal fun FormDialog(
    title: String,
    onClose: () -> Unit,
    confirm: @Composable () -> Unit,
    dismiss: (@Composable () -> Unit)? = null,
    gap: Dp = 12.dp,
    beside: (@Composable ColumnScope.() -> Unit)? = null,
    content: @Composable ColumnScope.() -> Unit,
) {
    if (!lowScreen()) {
        AlertDialog(
            onDismissRequest = onClose,
            title = { Text(title) },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(gap)) {
                    content()
                    beside?.invoke(this)
                }
            },
            confirmButton = confirm,
            dismissButton = dismiss,
        )
        return
    }
    RoomyWindow(onClose) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(
                title,
                Modifier.weight(1f).padding(horizontal = 8.dp),
                style = MaterialTheme.typography.titleMedium,
                maxLines = 1,
            )
            dismiss?.invoke()
            confirm()
        }
        Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(24.dp)) {
            Half(gap, content)
            beside?.let { Half(gap, it) }
        }
    }
}

@Composable
private fun RowScope.Half(gap: Dp, content: @Composable ColumnScope.() -> Unit) {
    Column(
        Modifier.weight(1f).fillMaxHeight().verticalScroll(rememberScrollState()).padding(vertical = 4.dp),
        Arrangement.spacedBy(gap),
        content = content,
    )
}
