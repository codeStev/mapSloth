package app.mapsloth.ui

import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.unit.dp

/** Below this height the screen is that of a phone held sideways. */
private val LOW_SCREEN = 480.dp

/** Whether the screen is low, so that what isn't needed all the time has to make room. */
@Composable
internal fun lowScreen(): Boolean = LocalWindowInfo.current.containerDpSize.height < LOW_SCREEN
