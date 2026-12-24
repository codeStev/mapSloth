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
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.sp
import uniffi.mapsloth_session.Pixels
import uniffi.mapsloth_session.Point
import uniffi.mapsloth_session.Shape
import uniffi.mapsloth_session.Style
import kotlin.math.roundToInt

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

/** A stroke's colour and width in logical pixels, as the desktop draws it. */
private data class Pen(val color: Color, val width: Float)

private val PENS = mapOf(
    Style.DRAFT to Pen(Canvas.draft, 2f),
    Style.NEXT to Pen(Canvas.draft, 2f),
    Style.HIGHLIGHT to Pen(Canvas.select, 2f),
    Style.WARNING to Pen(Canvas.warning, 4f),
    Style.NOTICE to Pen(Canvas.notice, 5f),
    Style.BRUSH to Pen(Canvas.brush, 1.5f),
    Style.BRUSH_EDGE to Pen(Canvas.brushEdge, 1f),
    Style.SELECTION to Pen(Canvas.select, 1f),
)

/** Radius of a draft's points and padding of labels, in logical pixels. */
private const val DOT = 4f
private const val LABEL_PADDING = 4f

/** Radius of the rotate handle and size of the corners, in logical pixels. */
private const val KNOB = 5f
private const val CORNER = 8f

/** How see-through: a selection box's fill, a frame, the placement preview. */
private const val FILL_ALPHA = 0.125f
private const val FRAME_ALPHA = 0.5f
private const val PREVIEW_ALPHA = 0.6f

/** The size of a label's text. */
private val LABEL_SIZE = 12.sp

/** How many decoded pictures are kept. */
private const val KEPT_BITMAPS = 8

/**
 * The active tool's overlay over the map (ADR-0036): drafts, dots, brush
 * rings, guides, handles, labels and the placement preview, in the map
 * area's logical pixels as the session gives them (`screen_overlay`).
 */
@Composable
fun MapOverlay(shapes: List<Shape>, modifier: Modifier = Modifier) {
    val text = rememberTextMeasurer()
    // Decoding a picture into a bitmap once per picture.
    val bitmaps = remember { HashMap<Pixels, ImageBitmap>() }
    Canvas(modifier) {
        for (shape in shapes) {
            when (shape) {
                is Shape.Line -> line(shape.points, shape.closed, shape.style)
                is Shape.Rect -> {
                    val (a, b) = shape.rect.min to shape.rect.max
                    line(listOf(a, Point(b.x, a.y), b, Point(a.x, b.y)), true, shape.style)
                }
                is Shape.Dots -> shape.points.forEach(::dot)
                is Shape.Circle -> circle(shape)
                is Shape.Guide -> guide(shape)
                is Shape.Handles -> handles(shape)
                is Shape.Label -> label(shape, text)
                is Shape.Image -> image(shape, bitmaps)
            }
        }
    }
}

/** The session's logical pixels as the canvas's. */
private fun DrawScope.at(p: Point) = Offset((p.x * density).toFloat(), (p.y * density).toFloat())

private fun DrawScope.line(points: List<Point>, closed: Boolean, style: Style) {
    if (points.size < 2) return
    val path = Path().apply {
        moveTo(at(points[0]).x, at(points[0]).y)
        points.drop(1).forEach { lineTo(at(it).x, at(it).y) }
        if (closed) close()
    }
    val pen = PENS.getValue(style)
    if (style == Style.SELECTION && closed) drawPath(path, Canvas.select.copy(alpha = FILL_ALPHA), style = Fill)
    drawPath(path, pen.color, style = Stroke(pen.width * density))
}

private fun DrawScope.dot(p: Point) {
    drawCircle(Canvas.draft, DOT * density, at(p))
    drawCircle(Canvas.draftDot, DOT * density, at(p), style = Stroke(density))
}

private fun DrawScope.circle(shape: Shape.Circle) {
    val pen = PENS.getValue(shape.style)
    drawCircle(pen.color, (shape.radius * density).toFloat(), at(shape.center), style = Stroke(pen.width * density))
}

/** A snap guide: a line across the map area. */
private fun DrawScope.guide(shape: Shape.Guide) {
    val at = (shape.at * density).toFloat()
    val from = if (shape.vertical) Offset(at, 0f) else Offset(0f, at)
    val to = if (shape.vertical) Offset(at, size.height) else Offset(size.width, at)
    drawLine(Canvas.draft, from, to, strokeWidth = density)
}

/**
 * The selection's handles as the desktop draws them: the frame, the rotate
 * handle above its middle (where the Select tool looks for it) and the four
 * corners for scaling.
 */
private fun DrawScope.handles(shape: Shape.Handles) {
    val a = at(shape.rect.min)
    val b = at(shape.rect.max)
    val faint = Canvas.select.copy(alpha = FRAME_ALPHA)
    val line = Stroke(density)
    drawRect(faint, a, Size(b.x - a.x, b.y - a.y), style = line)
    val top = Offset((a.x + b.x) / 2, a.y)
    val knob = Offset(top.x, top.y - ROTATE_HANDLE_OFFSET * density)
    drawLine(faint, top, knob, strokeWidth = density)
    drawCircle(Canvas.select, KNOB * density, knob)
    drawCircle(Canvas.onSelect, KNOB * density, knob, style = line)
    val side = CORNER * density
    for (c in listOf(a, Offset(b.x, a.y), b, Offset(a.x, b.y))) {
        val corner = Offset(c.x - side / 2, c.y - side / 2)
        drawRect(Canvas.ink, corner, Size(side, side))
        drawRect(Canvas.onSelect, corner, Size(side, side), style = line)
    }
}

private fun DrawScope.label(shape: Shape.Label, text: TextMeasurer) {
    val measured = text.measure(shape.text, TextStyle(color = Canvas.ink, fontSize = LABEL_SIZE))
    val at = at(shape.at)
    val pad = LABEL_PADDING * density
    drawRect(
        Canvas.card,
        Offset(at.x - pad, at.y - pad),
        Size(measured.size.width + 2 * pad, measured.size.height + 2 * pad),
    )
    drawText(measured, topLeft = at)
}

/** The placement preview: the picture at its place, turned about its origin, see-through. */
private fun DrawScope.image(shape: Shape.Image, bitmaps: HashMap<Pixels, ImageBitmap>) {
    val bitmap = bitmaps.getOrPut(shape.picture) {
        if (bitmaps.size > KEPT_BITMAPS) bitmaps.clear()
        shape.picture.bitmap()
    }
    val at = at(shape.at)
    val origin = at(shape.origin)
    val w = (shape.size.x * density).roundToInt().coerceAtLeast(1)
    val h = (shape.size.y * density).roundToInt().coerceAtLeast(1)
    rotate(shape.rotation.toFloat(), pivot = at) {
        translate(at.x - origin.x, at.y - origin.y) {
            drawImage(bitmap, dstOffset = IntOffset.Zero, dstSize = IntSize(w, h), alpha = PREVIEW_ALPHA)
        }
    }
}
