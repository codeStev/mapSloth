package app.mapsloth.ui

import androidx.compose.foundation.Canvas
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Fill
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.sp
import kotlin.math.roundToInt
import uniffi.mapsloth_session.Pixels
import uniffi.mapsloth_session.Point
import uniffi.mapsloth_session.Shape
import uniffi.mapsloth_session.Style

/** The canvas tokens (sloth-ui `tokens.json`, the same in every theme, ADR-0063/0072). */
private object Canvas {
    val select = Color(0xFFF0B44C)
    val draft = Color(0xFF6CC4E8)
    val draftDot = Color(0xFF0B2A36)
    val warning = Color(0xFFF26B5E)
    val notice = Color(0xFFFFA020)
    val brush = Color(0xCCFFFFFF)
    val brushEdge = Color(0x66FFFFFF)
    val card = Color(0xE61D1F22)
    val ink = Color(0xFFECE8E1)
    val onSelect = Color(0xFF101214)
}

/** How far above the selection the rotate handle sits (logical pixels), as `mapsloth_tools::ROTATE_HANDLE_OFFSET`. */
private const val ROTATE_HANDLE_OFFSET = 24f

/** A style's colour and width (logical pixels), as the desktop draws it. */
private fun stroke(style: Style): Pair<Color, Float> = when (style) {
    Style.DRAFT, Style.NEXT -> Canvas.draft to 2f
    Style.HIGHLIGHT -> Canvas.select to 2f
    Style.WARNING -> Canvas.warning to 4f
    Style.NOTICE -> Canvas.notice to 5f
    Style.BRUSH -> Canvas.brush to 1.5f
    Style.BRUSH_EDGE -> Canvas.brushEdge to 1f
    Style.SELECTION -> Canvas.select to 1f
}

/**
 * The active tool's overlay over the map (ADR-0036): drafts, dots, brush
 * rings, guides, handles, labels and the placement preview, in the map
 * area's logical pixels as the session gives them (`screen_overlay`).
 */
@Composable
fun MapOverlay(shapes: List<Shape>, modifier: Modifier = Modifier) {
    val density = LocalDensity.current.density
    val text = rememberTextMeasurer()
    // Decoding a picture into a bitmap once per picture.
    val bitmaps = remember { HashMap<Pixels, ImageBitmap>() }
    Canvas(modifier) {
        fun o(p: Point) = Offset((p.x * density).toFloat(), (p.y * density).toFloat())
        fun line(points: List<Point>, closed: Boolean, style: Style) {
            if (points.size < 2) return
            val path = Path().apply {
                moveTo(o(points[0]).x, o(points[0]).y)
                points.drop(1).forEach { lineTo(o(it).x, o(it).y) }
                if (closed) close()
            }
            val (color, width) = stroke(style)
            if (style == Style.SELECTION && closed) drawPath(path, Canvas.select.copy(alpha = 0.125f), style = Fill)
            drawPath(path, color, style = Stroke(width * density))
        }
        for (shape in shapes) {
            when (shape) {
                is Shape.Line -> line(shape.points, shape.closed, shape.style)
                is Shape.Rect -> {
                    val (a, b) = shape.rect.min to shape.rect.max
                    line(listOf(a, Point(b.x, a.y), b, Point(a.x, b.y)), true, shape.style)
                }
                is Shape.Dots -> shape.points.forEach {
                    drawCircle(Canvas.draft, 4f * density, o(it))
                    drawCircle(Canvas.draftDot, 4f * density, o(it), style = Stroke(1f * density))
                }
                is Shape.Circle -> {
                    val (color, width) = stroke(shape.style)
                    drawCircle(color, (shape.radius * density).toFloat(), o(shape.center), style = Stroke(width * density))
                }
                is Shape.Guide -> {
                    val at = (shape.at * density).toFloat()
                    val (from, to) = if (shape.vertical) Offset(at, 0f) to Offset(at, size.height)
                    else Offset(0f, at) to Offset(size.width, at)
                    drawLine(Canvas.draft, from, to, strokeWidth = 1f * density)
                }
                is Shape.Handles -> {
                    // As the desktop draws them: the frame, the rotate
                    // handle 24 above its middle (the Select tool's
                    // ROTATE_HANDLE_OFFSET, where it looks for it) and the
                    // four corners for scaling.
                    val a = o(shape.rect.min)
                    val b = o(shape.rect.max)
                    val faint = Canvas.select.copy(alpha = 0.5f)
                    val line = 1f * density
                    drawRect(faint, a, Size(b.x - a.x, b.y - a.y), style = Stroke(line))
                    val top = Offset((a.x + b.x) / 2, a.y)
                    val knob = Offset(top.x, top.y - ROTATE_HANDLE_OFFSET * density)
                    drawLine(faint, top, knob, strokeWidth = line)
                    drawCircle(Canvas.select, 5f * density, knob)
                    drawCircle(Canvas.onSelect, 5f * density, knob, style = Stroke(line))
                    val h = 8f * density
                    for (c in listOf(a, Offset(b.x, a.y), b, Offset(a.x, b.y))) {
                        val corner = Offset(c.x - h / 2, c.y - h / 2)
                        drawRect(Canvas.ink, corner, Size(h, h))
                        drawRect(Canvas.onSelect, corner, Size(h, h), style = Stroke(line))
                    }
                }
                is Shape.Label -> {
                    val measured = text.measure(shape.text, TextStyle(color = Canvas.ink, fontSize = 12.sp))
                    val at = o(shape.at)
                    val pad = 4f * density
                    drawRect(
                        Canvas.card,
                        Offset(at.x - pad, at.y - pad),
                        Size(measured.size.width + 2 * pad, measured.size.height + 2 * pad),
                    )
                    drawText(measured, topLeft = at)
                }
                is Shape.Image -> image(shape, bitmaps, density)
            }
        }
    }
}

/** The placement preview: the picture at its place, turned about its origin, see-through. */
private fun DrawScope.image(shape: Shape.Image, bitmaps: HashMap<Pixels, ImageBitmap>, density: Float) {
    val bitmap = bitmaps.getOrPut(shape.picture) {
        if (bitmaps.size > 8) bitmaps.clear()
        shape.picture.bitmap()
    }
    val at = Offset((shape.at.x * density).toFloat(), (shape.at.y * density).toFloat())
    val origin = Offset((shape.origin.x * density).toFloat(), (shape.origin.y * density).toFloat())
    val w = (shape.size.x * density).roundToInt().coerceAtLeast(1)
    val h = (shape.size.y * density).roundToInt().coerceAtLeast(1)
    rotate(shape.rotation.toFloat(), pivot = at) {
        translate(at.x - origin.x, at.y - origin.y) {
            drawImage(bitmap, dstOffset = IntOffset.Zero, dstSize = IntSize(w, h), alpha = 0.6f)
        }
    }
}
