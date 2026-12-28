package app.mapsloth.bridge

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import uniffi.mapsloth_android.MapSloth
import uniffi.mapsloth_android.ThemeColors
import uniffi.mapsloth_android.ThemeRow

/** The app's theme (ADR-0112); [chosen] shows what a choice has to say, [redraw] draws the map again. */
class Look internal constructor(
    private val session: MapSloth,
    private val redraw: () -> Unit,
    private val chosen: () -> Unit,
) {
    /** The themes to choose from, "Follow the system" first. */
    var themes: List<ThemeRow> by mutableStateOf(session.themes())
        private set

    /** What is wrong with the user's own theme files. */
    val problems: List<String> = session.themeProblems()

    /** Shows the theme [id] from now on. */
    fun choose(id: String) {
        session.chooseTheme(id)
        themes = session.themes()
        chosen()
    }

    /** The chosen theme's colours while the system is [dark] or light; the map's surroundings take them too. */
    fun colors(dark: Boolean): ThemeColors = session.theme(dark).also { redraw() }
}
