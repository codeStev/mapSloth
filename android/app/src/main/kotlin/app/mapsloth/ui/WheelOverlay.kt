package app.mapsloth.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import uniffi.mapsloth_session.Point
import uniffi.mapsloth_session.ToolWheel
import uniffi.mapsloth_session.WheelEntry

/** The size of a place on the wheel. */
private val SPOT = 64.dp

/** How faded an entry is that can't run now. */
private const val OFF = 0.4f

/**
 * The tool wheel (ADR-0105): the tools used last, undo and redo around the
 * current tool. Drawn only: the map gets the pointer, the session picks.
 */
@Composable
fun WheelOverlay(wheel: ToolWheel, modifier: Modifier = Modifier) {
    Box(modifier.testTag("tool-wheel")) {
        val across = (2 * wheel.radius).dp
        Box(
            Modifier.around(wheel.middle, across).background(Canvas.card, CircleShape)
                .border(1.dp, Canvas.casing, CircleShape),
        )
        Spot(
            wheel.tool,
            wheel.toolIcon,
            Canvas.ink,
            Modifier.around(wheel.middle, SPOT).border(1.dp, Canvas.ink.copy(alpha = OFF), CircleShape),
        )
        for (entry in wheel.entries) Entry(entry)
    }
}

@Composable
private fun Entry(entry: WheelEntry) {
    Spot(
        entry.label,
        entry.icon,
        if (entry.chosen) Canvas.onSelect else Canvas.ink,
        Modifier.around(entry.at, SPOT)
            .testTag("wheel:${entry.command}")
            .alpha(if (entry.enabled) 1f else OFF)
            .background(if (entry.chosen) Canvas.select else Color.Transparent, CircleShape),
    )
}

@Composable
private fun Spot(label: String, icon: String, ink: Color, modifier: Modifier) {
    Column(
        modifier,
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(2.dp, Alignment.CenterVertically),
    ) {
        if (icon.isNotEmpty()) Icon(pathIcon(icon), contentDescription = null, Modifier.size(20.dp), tint = ink)
        Text(
            label,
            color = ink,
            style = MaterialTheme.typography.labelSmall,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/** A square [size] wide around [middle], a point of the map area. */
private fun Modifier.around(middle: Point, size: Dp): Modifier =
    offset(middle.x.dp - size / 2, middle.y.dp - size / 2).size(size)
