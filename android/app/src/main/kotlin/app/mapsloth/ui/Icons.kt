package app.mapsloth.ui

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.unit.dp

private val icons = HashMap<String, ImageVector>()

/**
 * An icon from SVG path data on a 24 grid, stroked like the desktop's
 * `Icon` (sloth-ui): 1.75 wide, round ends, no fill. Tools give theirs as
 * `ToolInfo.icon` (ADR-0055). Tinted by the `Icon` that shows it.
 */
fun pathIcon(data: String): ImageVector = icons.getOrPut(data) {
    ImageVector.Builder(defaultWidth = 24.dp, defaultHeight = 24.dp, viewportWidth = 24f, viewportHeight = 24f)
        .addPath(
            pathData = PathParser().parsePathString(data).toNodes(),
            fill = null,
            stroke = SolidColor(Color.White),
            strokeLineWidth = 1.75f,
            strokeLineCap = StrokeCap.Round,
            strokeLineJoin = StrokeJoin.Round,
        )
        .build()
}

/** Icons of the app's own controls (the desktop's, ADR-0060). */
object AppIcons {
    const val BACK = "M19 12H5M11 6l-6 6 6 6"
    const val UNDO = "M9 14L4 9l5-5M4 9h11a5 5 0 0 1 0 10h-3"
    const val REDO = "M15 14l5-5-5-5M20 9H9a5 5 0 0 0 0 10h3"

    /** An eye: a layer shown; crossed out: hidden. */
    const val SHOWN = "M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12zM15 12a3 3 0 1 1-6 0a3 3 0 1 1 6 0z"
    const val HIDDEN =
        "M3 3l18 18M10.6 6.1A10 10 0 0 1 12 6c6 0 10 6 10 6a17 17 0 0 1-3.2 3.8M6.6 6.6C3.9 8.3 2 12 2 12s4 6 10 6a9.7 9.7 0 0 0 5.4-1.6"
    const val LOCKED = "M6 11h12v9H6zM8.5 11V7.5a3.5 3.5 0 0 1 7 0V11"
    const val UNLOCKED = "M6 11h12v9H6zM8.5 11V7.5a3.5 3.5 0 0 1 6.8-1.2"
    const val MORE = "M12 5v.01M12 12v.01M12 19v.01"
    const val FIT = "M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5"

    /** How background work went: a tick, a warning sign, a square. */
    const val DONE = "M4 12l5 5L20 6"
    const val WARNING = "M12 3l10 18H2zM12 10v5M12 18v.01"
    const val STOPPED = "M6 6h12v12H6z"
    const val HELP = "M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18zM9.5 9.5a2.5 2.5 0 1 1 3.5 2.3c-.7.3-1 .8-1 1.7M12 16.5v.01"
}
