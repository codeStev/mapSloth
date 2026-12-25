package app.mapsloth.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties

/** A window with as much room as there is: all of a phone, a large card on a tablet. */
@Composable
internal fun RoomyWindow(
    close: () -> Unit,
    modifier: Modifier = Modifier,
    content: @Composable ColumnScope.() -> Unit,
) {
    val low = lowScreen()
    Dialog(close, DialogProperties(usePlatformDefaultWidth = false)) {
        Surface(
            if (low) modifier.fillMaxSize() else modifier.padding(32.dp).widthIn(max = 840.dp).fillMaxSize(),
            shape = RoundedCornerShape(if (low) 0.dp else 28.dp),
        ) {
            Column(Modifier.padding(horizontal = 16.dp, vertical = 4.dp), content = content)
        }
    }
}

/** A [RoomyWindow] whose [content] gets everything below the one line of the bar. */
@Composable
internal fun RoomyDialog(
    title: String,
    closeTag: String,
    close: () -> Unit,
    onBack: (() -> Unit)? = null,
    actions: @Composable RowScope.() -> Unit = {},
    content: @Composable ColumnScope.() -> Unit,
) {
    RoomyWindow(close) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            if (onBack != null) {
                IconButton(onBack, Modifier.testTag("dialog-up")) {
                    Icon(pathIcon(AppIcons.BACK), contentDescription = "Up")
                }
            }
            Text(
                title,
                Modifier.weight(1f).padding(horizontal = 8.dp),
                style = MaterialTheme.typography.titleMedium,
                maxLines = 1,
                // The end of a path says where one is.
                overflow = TextOverflow.StartEllipsis,
            )
            TextButton(close, Modifier.testTag(closeTag)) { Text("Close") }
            actions()
        }
        content()
    }
}
