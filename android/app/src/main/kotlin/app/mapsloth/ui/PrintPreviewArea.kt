package app.mapsloth.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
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
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import uniffi.mapsloth_android.PrintView
import uniffi.mapsloth_session.Composed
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
fun PrintPreviewArea(view: PrintView, modifier: Modifier = Modifier) {
    var wanted by remember { mutableStateOf(Shown.JOINED) }
    val choices = Shown.entries.filter { it != Shown.BACK || view.preview?.duplex == true }
    val shown = if (wanted in choices) wanted else Shown.JOINED
    Column(modifier.background(MaterialTheme.colorScheme.background)) {
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 8.dp),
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
            if (view.busy) Text("Updating the preview…", color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        val pages = view.preview?.let { pages(it, shown) }.orEmpty()
        // One poster fills the area; sheets and several posters share it.
        val columns = if (pages.size == 1) GridCells.Fixed(1) else GridCells.Adaptive(260.dp)
        LazyVerticalGrid(
            columns,
            Modifier.fillMaxSize().testTag("print-pages"),
            contentPadding = PaddingValues(20.dp),
            horizontalArrangement = Arrangement.spacedBy(20.dp),
            verticalArrangement = Arrangement.spacedBy(20.dp),
        ) {
            items(pages) { Page(it) }
        }
    }
}

private fun pages(preview: PrintPreview, shown: Shown): List<Composed> = when (shown) {
    Shown.JOINED -> preview.joined
    Shown.BACK -> preview.joinedBack
    Shown.SHEETS -> preview.sheets
}

/** One page: its map parts, lines and texts, from millimetres to its size on screen. */
@Composable
private fun Page(page: Composed) {
    val measurer = rememberTextMeasurer()
    val bitmap = remember(page) { page.image.bitmap() }
    val strokes = remember(page) {
        page.strokes.map { it to PathParser().parsePathString(it.commands).toPath(Path()) }
    }
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(page.title, style = MaterialTheme.typography.labelMedium)
        Box(Modifier.fillMaxWidth().aspectRatio((page.paper.width / page.paper.height).toFloat())) {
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
        }
    }
}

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
