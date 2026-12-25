package app.mapsloth.ui

import androidx.compose.foundation.interaction.InteractionSource
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsHoveredAsState
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Popup
import androidx.compose.ui.window.PopupPositionProvider

/**
 * Off what it names by [gap] pixels, so the pen above that never gets over
 * the name: at its right ([beside]), else below it, or above where there
 * is no room; always inside the window.
 */
private class OffTheIcon(private val gap: Int, private val beside: Boolean) : PopupPositionProvider {
    override fun calculatePosition(
        anchorBounds: IntRect,
        windowSize: IntSize,
        layoutDirection: LayoutDirection,
        popupContentSize: IntSize,
    ): IntOffset {
        if (beside) {
            return IntOffset(anchorBounds.right + gap, anchorBounds.center.y - popupContentSize.height / 2)
        }
        val left = anchorBounds.center.x - popupContentSize.width / 2
        val below = anchorBounds.bottom + gap
        val fits = below + popupContentSize.height <= windowSize.height
        return IntOffset(
            left.coerceIn(0, maxOf(0, windowSize.width - popupContentSize.width)),
            if (fits) below else anchorBounds.top - gap - popupContentSize.height,
        )
    }
}

/** [name] off the icon it is put in, while a pen (or mouse) hovers over that ([over]); [beside] it in a rail. */
@Composable
internal fun HoverName(name: String, over: InteractionSource, beside: Boolean = false) {
    val hovered by over.collectIsHoveredAsState()
    if (!hovered) return
    val gap = with(LocalDensity.current) { 8.dp.roundToPx() }
    Popup(remember(gap, beside) { OffTheIcon(gap, beside) }) {
        Surface(
            Modifier.testTag("hover-name"),
            shape = RoundedCornerShape(8.dp),
            color = MaterialTheme.colorScheme.inverseSurface,
        ) {
            Text(
                name,
                Modifier.padding(horizontal = 10.dp, vertical = 6.dp),
                style = MaterialTheme.typography.labelLarge,
                maxLines = 1,
            )
        }
    }
}

/** A button of only an [icon] (a path), which says its [name] to a hovering pen and to screen readers. */
@Composable
internal fun NamedIconButton(
    name: String,
    icon: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    tint: Color? = null,
) {
    val touch = remember { MutableInteractionSource() }
    IconButton(onClick, modifier, enabled, interactionSource = touch) {
        Icon(pathIcon(icon), contentDescription = name, tint = tint ?: LocalContentColor.current)
        HoverName(name, touch)
    }
}
