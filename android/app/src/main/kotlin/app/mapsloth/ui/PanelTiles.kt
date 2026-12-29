package app.mapsloth.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.mapsloth.bridge.Core
import app.mapsloth.bridge.PanelSlot
import uniffi.mapsloth_session.AssetItem
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.PanelEvent

/**
 * Assets or colours as tiles: a tap picks one (`ListPick`, as the
 * desktop's click), its × takes it out (`Remove`), and under them a button
 * picks another asset for the chosen one in the library (`Drop`: there is
 * no dragging from a sheet). Without tiles, [empty] says so.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun PanelTiles(core: Core, list: TileList, empty: String) {
    val send: (PanelEvent) -> Unit = { core.send(Intent.Panel(it)) }
    if (list.items.isEmpty() && empty.isNotEmpty()) {
        Text(empty, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
    }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        FlowRow(
            Modifier.fillMaxWidth().testTag("panel:${list.id}"),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            list.items.forEachIndexed { i, item ->
                Box {
                    Tile(core, item, Modifier.testTag("panel:${list.id}:$i")) {
                        send(PanelEvent.ListPick(list.id, i.toULong()))
                    }
                    if (list.removable && !item.adds) {
                        RemoveBadge(Modifier.align(Alignment.TopEnd).testTag("panel-remove:${list.id}:$i")) {
                            send(PanelEvent.Remove(list.id, i.toULong()))
                        }
                    }
                }
            }
        }
        list.slot()?.let { index ->
            OutlinedButton(
                onClick = { core.slot = PanelSlot(list.id, index.toULong()) },
                Modifier.testTag("panel-choose:${list.id}"),
            ) { Text(if (list.items[index].asset == null) "Choose from the library…" else "Replace…") }
        }
    }
}

@Composable
private fun Tile(core: Core, item: AssetItem, modifier: Modifier, onPick: () -> Unit) {
    val color = item.color?.ui()
    val border = if (item.selected) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outlineVariant
    // What an empty entry says needs more room than a picture.
    val says = item.asset == null && color == null && !item.adds && item.empty.isNotEmpty()
    Column(
        modifier.width(if (says) 120.dp else 72.dp).clip(RoundedCornerShape(10.dp)).clickable(onClick = onPick),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(
            Modifier.size(if (says) 120.dp else 56.dp, 56.dp).clip(RoundedCornerShape(10.dp))
                .background(color ?: MaterialTheme.colorScheme.surfaceVariant)
                .border(if (item.selected) 2.dp else 1.dp, border, RoundedCornerShape(10.dp)),
            contentAlignment = Alignment.Center,
        ) { TileContent(core, item, color) }
        if (item.caption.isNotEmpty()) {
            Text(
                item.caption,
                style = MaterialTheme.typography.labelSmall,
                textAlign = TextAlign.Center,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

/** The asset's picture, a "+", or what an empty entry says. */
@Composable
private fun TileContent(core: Core, item: AssetItem, color: Color?) {
    val thumb = item.asset?.let { hash -> rememberThumbnail(core, hash).value }
    when {
        thumb != null -> Image(thumb, contentDescription = item.caption, Modifier.size(52.dp))
        item.adds -> Text("+", style = MaterialTheme.typography.titleLarge)
        item.asset == null && color == null -> Text(
            item.empty,
            Modifier.padding(4.dp),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
            style = MaterialTheme.typography.labelSmall,
            maxLines = 3,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/** The × at a tile's corner. */
@Composable
private fun RemoveBadge(modifier: Modifier, onClick: () -> Unit) {
    Box(
        modifier.size(28.dp).clip(CircleShape).clickable(onClick = onClick)
            .semantics { contentDescription = "Take it out" },
        contentAlignment = Alignment.Center,
    ) {
        Box(
            Modifier.size(20.dp).clip(CircleShape).background(MaterialTheme.colorScheme.surface)
                .border(1.dp, MaterialTheme.colorScheme.outline, CircleShape),
            contentAlignment = Alignment.Center,
        ) { Text("×", style = MaterialTheme.typography.labelMedium) }
    }
}
