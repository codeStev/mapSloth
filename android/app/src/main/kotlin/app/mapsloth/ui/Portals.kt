package app.mapsloth.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.mapsloth.bridge.Core
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.Point
import uniffi.mapsloth_session.PortalMarker
import uniffi.mapsloth_session.PortalView

/** The canvas tokens `canvas-portal` and `canvas-link-label` (sloth-ui `tokens.json`). */
private val PORTAL = Color(0xFF6CC4E8)
private val PORTAL_LABEL = Color(0xFFB8ECFF)

/** How see-through a portal's area is, selected or not. */
private const val SELECTED_ALPHA = 0.19f
private const val AREA_ALPHA = 0.08f

/** The width of a link's line, the size of a portal's name and its gap to the area's corner. */
private const val LINK_WIDTH = 1.5f
private const val NAME_GAP = 3f
private val NAME_SIZE = 12.sp

/** The portals' areas, their names and the links between them, as the desktop draws them. */
@Composable
fun PortalMarks(view: PortalView?, modifier: Modifier = Modifier) {
    val text = rememberTextMeasurer()
    Canvas(modifier) {
        view?.markers?.forEach { marker(it, text) }
        view?.links?.forEach { link ->
            drawLine(PORTAL, at(link.from), at(link.to), LINK_WIDTH * density)
        }
    }
}

private fun DrawScope.at(p: Point) = Offset((p.x * density).toFloat(), (p.y * density).toFloat())

private fun DrawScope.marker(marker: PortalMarker, text: TextMeasurer) {
    val a = at(marker.rect.min)
    val b = at(marker.rect.max)
    val size = Size(b.x - a.x, b.y - a.y)
    drawRect(PORTAL.copy(alpha = if (marker.selected) SELECTED_ALPHA else AREA_ALPHA), a, size)
    drawRect(PORTAL, a, size, style = Stroke((if (marker.selected) 2f else 1f) * density))
    val name = text.measure(marker.label, TextStyle(color = PORTAL_LABEL, fontSize = NAME_SIZE), softWrap = false)
    drawText(name, topLeft = a + Offset(NAME_GAP * density, NAME_GAP * density))
}

/** Where the selected portal leads, going there, and linking it to another map's portal (ADR-0033). */
@Composable
fun PortalLinks(core: Core, view: PortalView) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Section("PORTAL LINK")
        Text(view.target, Modifier.testTag("portal-target"), style = MaterialTheme.typography.bodySmall)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedButton({ core.send(Intent.PortalChooseMap) }, Modifier.testTag("portal-choose-map")) {
                Text("Link map…")
            }
            OutlinedButton({ core.send(Intent.PortalFollow) }, Modifier.testTag("portal-follow")) { Text("Go to") }
        }
        if (view.linkChoices.isNotEmpty()) LinkChoice(core, view.linkChoices)
    }
}

/** The other map's portals: one to link to. */
@Composable
private fun LinkChoice(core: Core, choices: List<String>) {
    var chosen by remember(choices) { mutableIntStateOf(0) }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Column(Modifier.weight(1f)) {
            OptionMenu(choices[chosen], choices, "portal-link-choice") { chosen = it }
        }
        Button({ core.send(Intent.PortalLink(chosen.toULong())) }, Modifier.testTag("portal-link")) { Text("Link") }
    }
}
