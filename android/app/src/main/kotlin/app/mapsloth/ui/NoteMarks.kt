package app.mapsloth.ui

import androidx.compose.foundation.Canvas
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.sp
import uniffi.mapsloth_session.NoteMark

/** A marker's radius and its ring's width in logical pixels, and its key's size (the desktop's). */
private const val RADIUS = 11f
private const val RING = 2f
private val KEY_SIZE = 11.sp

/** The notes' keys in circles where the notes are, as the desktop draws them. */
@Composable
fun NoteMarks(notes: List<NoteMark>, modifier: Modifier = Modifier) {
    val text = rememberTextMeasurer()
    Canvas(modifier) { notes.forEach { mark(it, text) } }
}

private fun DrawScope.mark(note: NoteMark, text: TextMeasurer) {
    val at = Offset((note.at.x * density).toFloat(), (note.at.y * density).toFloat())
    drawCircle(if (note.selected) Canvas.select else Canvas.card, RADIUS * density, at)
    drawCircle(Canvas.select, (RADIUS - RING / 2) * density, at, style = Stroke(RING * density))
    val ink = if (note.selected) Canvas.onSelect else Canvas.select
    val key = text.measure(note.key, TextStyle(ink, KEY_SIZE, FontWeight.Bold), softWrap = false)
    drawText(key, topLeft = at - Offset(key.size.width / 2f, key.size.height / 2f))
}
