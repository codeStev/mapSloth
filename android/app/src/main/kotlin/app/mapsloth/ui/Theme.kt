package app.mapsloth.ui

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.Color
import app.mapsloth.bridge.Core
import uniffi.mapsloth_android.ThemeColors

/** Moss Dark, the default (sloth-ui `tokens.json`), until the session runs. */
val MOSS_DARK = ThemeColors(
    light = false,
    ground = 0xFF101214u,
    panel = 0xFF181B1Eu,
    raised = 0xFF22262Bu,
    line = 0xFF353B41u,
    edge = 0xFF6B737Cu,
    ink = 0xFFECE8E1u,
    inkMuted = 0xFFA3A9B0u,
    moss = 0xFF8FCA7Au,
    torch = 0xFFF0B44Cu,
    rune = 0xFF6CC4E8u,
    ember = 0xFFF26B5Eu,
    onAccent = 0xFF101214u,
)

private fun UInt.color() = Color(toInt())

/** The suite's roles as Material's (ADR-0112). */
private fun scheme(theme: ThemeColors): ColorScheme {
    val base = if (theme.light) lightColorScheme() else darkColorScheme()
    val (panel, raised) = theme.panel.color() to theme.raised.color()
    val (ink, muted) = theme.ink.color() to theme.inkMuted.color()
    val onAccent = theme.onAccent.color()
    return base.copy(
        primary = theme.moss.color(),
        onPrimary = onAccent,
        primaryContainer = raised,
        onPrimaryContainer = theme.moss.color(),
        secondary = theme.torch.color(),
        onSecondary = onAccent,
        secondaryContainer = theme.line.color(),
        onSecondaryContainer = ink,
        tertiary = theme.rune.color(),
        onTertiary = onAccent,
        error = theme.ember.color(),
        onError = onAccent,
        background = theme.ground.color(),
        onBackground = ink,
        surface = panel,
        onSurface = ink,
        surfaceVariant = raised,
        onSurfaceVariant = muted,
        surfaceTint = panel,
        surfaceContainerLowest = theme.ground.color(),
        surfaceContainerLow = panel,
        surfaceContainer = panel,
        surfaceContainerHigh = raised,
        surfaceContainerHighest = raised,
        outline = theme.edge.color(),
        outlineVariant = theme.line.color(),
    )
}

/** The theme chosen in [core] (Moss Dark before there is one). */
@Composable
fun themeOf(core: Core?): ThemeColors {
    val dark = isSystemInDarkTheme()
    return remember(core, core?.look?.themes, dark) { core?.look?.colors(dark) ?: MOSS_DARK }
}

@Composable
fun MapSlothTheme(theme: ThemeColors = MOSS_DARK, content: @Composable () -> Unit) {
    val colors = remember(theme) { scheme(theme) }
    MaterialTheme(colorScheme = colors) {
        // Text and icons without a colour of their own: black by default,
        // unreadable on the dark ground.
        CompositionLocalProvider(LocalContentColor provides colors.onSurface, content = content)
    }
}
