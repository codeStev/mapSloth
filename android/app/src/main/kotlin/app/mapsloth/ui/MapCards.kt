package app.mapsloth.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import app.mapsloth.bridge.Core
import uniffi.mapsloth_android.LegendRow
import uniffi.mapsloth_session.Intent

/** How faded open and broken doors are in the legend, as their marks. */
private const val FADED = 0.5f

private val CARD = RoundedCornerShape(14.dp)

/** What lies on the map at its bottom left: the legend and Wall check. */
@Composable
fun MapCards(core: Core, modifier: Modifier = Modifier) {
    Column(modifier, verticalArrangement = Arrangement.spacedBy(8.dp)) {
        // Nothing new can go on it: said before a tap is refused.
        core.levels?.layer?.takeIf { it.locked }?.let { layer ->
            Row(
                Modifier.card().testTag("layer-locked").padding(start = 12.dp, end = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text("${layer.name} is locked", style = MaterialTheme.typography.bodyMedium)
                TextButton({ core.send(Intent.ToggleLayerLocked(layer.id)) }, Modifier.testTag("unlock-layer")) {
                    Text("Unlock")
                }
            }
        }
        if (core.legend.isNotEmpty()) {
            Legend(core.legend, core.legendFolded, Modifier.weight(1f, fill = false)) {
                core.legendFolded = !core.legendFolded
            }
        }
        core.walls?.let { found ->
            Row(Modifier.card().padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                TextButton(onClick = { core.send(Intent.NextWallIssue) }, Modifier.testTag("next-wall-issue")) {
                    Text("${found.summary}  ▶", color = MaterialTheme.colorScheme.error)
                }
                if (found.overlaps) {
                    TextButton(onClick = { core.send(Intent.FixOverlaps) }, Modifier.testTag("fix-overlaps")) {
                        Text("Fix overlaps")
                    }
                }
            }
        }
    }
}

/** What the colours of the wall and door marks mean (ADR-0072); a tap folds it to its name or opens it. It scrolls where it has no room. */
@Composable
private fun Legend(rows: List<LegendRow>, folded: Boolean, modifier: Modifier, onFold: () -> Unit) {
    Column(
        modifier.card().testTag("legend-card").clickable(onClick = onFold)
            .verticalScroll(rememberScrollState()).padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Text(if (folded) "Legend  ▸" else "Legend  ▾", style = MaterialTheme.typography.labelLarge)
        if (folded) return@Column
        for (row in rows) {
            if (row.heading) {
                Text(
                    row.label,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    style = MaterialTheme.typography.labelSmall,
                )
            } else {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    val ink = Color(row.color.r.toInt(), row.color.g.toInt(), row.color.b.toInt())
                    Box(
                        Modifier.width(18.dp).height(if (row.bar) 6.dp else 3.dp)
                            .background(if (row.faded) ink.copy(alpha = FADED) else ink),
                    )
                    Text(row.label, style = MaterialTheme.typography.bodySmall)
                }
            }
        }
    }
}

@Composable
private fun Modifier.card(): Modifier = clip(CARD)
    .background(MaterialTheme.colorScheme.surface.copy(alpha = 0.9f))
    .border(1.dp, MaterialTheme.colorScheme.outlineVariant, CARD)
