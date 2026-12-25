package app.mapsloth.ui

import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/** Below this height the screen is that of a phone held sideways. */
private val LOW_SCREEN = 480.dp

/** Whether the screen is low, so that what isn't needed all the time has to make room. */
@Composable
internal fun lowScreen(): Boolean = LocalWindowInfo.current.containerDpSize.height < LOW_SCREEN

/** The space around what a panel shows. */
@Composable
internal fun panelPadding(): Dp = if (lowScreen()) 12.dp else 20.dp

/** How a panel's title is written. */
@Composable
internal fun panelTitle(): TextStyle = MaterialTheme.typography.run { if (lowScreen()) titleMedium else titleLarge }
