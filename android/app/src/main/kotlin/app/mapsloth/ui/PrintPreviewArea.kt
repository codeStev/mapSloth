package app.mapsloth.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.isSpecified
import app.mapsloth.bridge.Print
import uniffi.mapsloth_android.PrintView
import uniffi.mapsloth_session.Composed
import uniffi.mapsloth_session.PagePlace
import uniffi.mapsloth_session.PageText
import uniffi.mapsloth_session.PrintPreview
import kotlin.math.roundToInt

/** What of the print is shown. */
private enum class Shown(val label: String) {
    JOINED("Joined"),
    BACK("Back (from behind)"),
    SHEETS("Sheets"),
}

/** The poster as it gets glued together, or the sheets the printer prints (ADR-0093). */
@Composable
fun PrintPreviewArea(print: Print, view: PrintView, modifier: Modifier = Modifier) {
    var wanted by remember { mutableStateOf(Shown.JOINED) }
    val choices = Shown.entries.filter { it != Shown.BACK || view.preview?.duplex == true }
    val shown = if (wanted in choices) wanted else Shown.JOINED
    Column(modifier.background(MaterialTheme.colorScheme.background)) {
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = if (lowScreen()) 0.dp else 8.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            for (choice in choices) {
                FilterChip(
                    selected = choice == shown,
                    onClick = { wanted = choice },
                    label = { Text(choice.label) },
                    modifier = Modifier.testTag("print-view:${choice.name}"),
                )
            }
            if (view.preview?.byHand == true) {
                OutlinedButton(print::arrange, Modifier.testTag("print-arrange")) { Text("Arrange automatically") }
            } else if (shown != Shown.SHEETS && !view.busy) {
                Text("Drag a level to move it", color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            if (view.busy) Text("Updating the preview…", color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        val pages = view.preview?.let { pages(it, shown) }.orEmpty()
        // One poster fills the area; sheets and several posters share it.
        val columns = if (pages.size == 1) GridCells.Fixed(1) else GridCells.Adaptive(260.dp)
        val low = lowScreen()
        BoxWithConstraints {
            // On a phone a single poster is seen whole, between its title and the edge.
            val highest = if (low && pages.size == 1) maxHeight - 40.dp else Dp.Unspecified
            LazyVerticalGrid(
                columns,
                Modifier.fillMaxSize().testTag("print-pages"),
                contentPadding = PaddingValues(if (low) 8.dp else 20.dp),
                horizontalArrangement = Arrangement.spacedBy(20.dp),
                verticalArrangement = Arrangement.spacedBy(20.dp),
            ) {
                items(pages) { Page(print, it, highest) }
            }
        }
    }
}

private fun pages(preview: PrintPreview, shown: Shown): List<Composed> = when (shown) {
    Shown.JOINED -> preview.joined
    Shown.BACK -> preview.joinedBack
    Shown.SHEETS -> preview.sheets
}

/** One page, no higher than [highest]: its map parts, lines and texts, from millimetres to its size on screen. */
@Composable
private fun Page(print: Print, page: Composed, highest: Dp) {
    val measurer = rememberTextMeasurer()
    val bitmap = remember(page) { page.image.bitmap() }
    val strokes = remember(page) {
        page.strokes.map { it to PathParser().parsePathString(it.commands).toPath(Path()) }
    }
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(page.title, style = MaterialTheme.typography.labelMedium)
        val ratio = (page.paper.width / page.paper.height).toFloat()
        val widest = if (highest.isSpecified) highest * ratio else Dp.Unspecified
        BoxWithConstraints(Modifier.widthIn(max = widest).fillMaxWidth().aspectRatio(ratio)) {
            val mm = maxWidth / page.paper.width.toFloat()
            Canvas(Modifier.fillMaxSize().background(Color.White)) {
                drawImage(bitmap, dstSize = IntSize(size.width.roundToInt(), size.height.roundToInt()))
                val mm = (size.width / page.paper.width).toFloat()
                scale(mm, Offset.Zero) {
                    for ((stroke, path) in strokes) {
                        drawPath(path, grey(stroke.gray), style = Stroke(stroke.width.toFloat()))
                    }
                }
                page.texts.forEach { text(it, mm, measurer) }
            }
            for (place in page.places) Movable(print, place, mm)
        }
    }
}

/** A level on the joined poster, [mm] to a millimetre: dragging moves it, *Turn* turns it. */
@Composable
private fun Movable(print: Print, place: PagePlace, mm: Dp) {
    // Where it lies may change while it is held.
    val current by rememberUpdatedState(place)
    var moved by remember(place) { mutableStateOf<Offset?>(null) }
    val width = mm * place.size.width.toFloat()
    val corner = Modifier.offset(mm * place.corner.x.toFloat(), mm * place.corner.y.toFloat())
    val color = MaterialTheme.colorScheme.primary
    Box(
        corner
            .size(width, mm * place.size.height.toFloat())
            .testTag("print-place:${place.level}")
            .semantics { contentDescription = place.name }
            .pointerInput(mm) {
                detectDragGestures(
                    onDragCancel = { moved = null },
                    onDragEnd = {
                        val by = moved ?: Offset.Zero
                        moved = null
                        val x = current.corner.x + by.x / mm.toPx()
                        val y = current.corner.y + by.y / mm.toPx()
                        print.move(current.level, x, y)
                    },
                ) { change, by ->
                    change.consume()
                    moved = (moved ?: Offset.Zero) + by
                }
            },
    ) {
        val by = moved
        Canvas(Modifier.fillMaxSize()) {
            if (by != null) drawRect(color.copy(alpha = HELD), by)
            drawRect(color, by ?: Offset.Zero, style = Stroke(1.dp.toPx()))
        }
    }
    if (moved == null) {
        // Beside a small level, so there is room to grab it.
        val left = if (width > ROOMY) width - TURN else width
        FilledTonalButton(
            { print.turn(place.level) },
            corner.offset(x = left).padding(4.dp).testTag("print-turn-level:${place.level}"),
            contentPadding = PaddingValues(horizontal = 12.dp),
        ) { Text("Turn") }
    }
}

/** How strongly a level held shows. */
private const val HELD = 0.25f
private val TURN = 76.dp
private val ROOMY = 200.dp

private fun grey(level: Float) = Color(level, level, level)

/** A text centred where the page has it. */
private fun DrawScope.text(text: PageText, mm: Float, measurer: TextMeasurer) {
    val style = TextStyle(
        color = grey(text.gray),
        fontSize = (text.size * mm).toFloat().toSp(),
        fontWeight = if (text.bold) FontWeight.Bold else FontWeight.Normal,
    )
    val measured = measurer.measure(text.text, style, softWrap = false)
    val center = Offset((text.center.x * mm).toFloat(), (text.center.y * mm).toFloat())
    drawText(measured, topLeft = center - Offset(measured.size.width / 2f, measured.size.height / 2f))
}
