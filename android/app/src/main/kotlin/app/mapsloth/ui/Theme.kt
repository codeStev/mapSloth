package app.mapsloth.ui

import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.graphics.Color

/**
 * The dark Sloth Suite colours of the tablet design. Generating them from
 * `sloth-ui/tokens.json` (ADR-0060) comes with themes in phase 4.
 */
private val colors = darkColorScheme(
    primary = Color(0xFF8FCA7A),
    onPrimary = Color(0xFF101214),
    background = Color(0xFF101214),
    onBackground = Color(0xFFECE8E1),
    surface = Color(0xFF181B1E),
    onSurface = Color(0xFFECE8E1),
    surfaceVariant = Color(0xFF22262B),
    onSurfaceVariant = Color(0xFFA3A9B0),
    surfaceContainer = Color(0xFF181B1E),
    surfaceContainerHigh = Color(0xFF22262B),
    outline = Color(0xFF6B737C),
    outlineVariant = Color(0xFF353B41),
)

@Composable
fun MapSlothTheme(content: @Composable () -> Unit) {
    MaterialTheme(colorScheme = colors) {
        // Text and icons without a colour of their own: black by default,
        // unreadable on the dark ground.
        CompositionLocalProvider(LocalContentColor provides colors.onSurface, content = content)
    }
}
