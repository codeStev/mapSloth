package app.mapsloth.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.mapsloth.bridge.Core
import uniffi.mapsloth_session.CollectionRow
import uniffi.mapsloth_session.CollectionView
import uniffi.mapsloth_session.Intent

/** What a new category is called until it is renamed. */
private const val NEW_CATEGORY = "New category"

/**
 * The map collection (ADR-0119): the maps of a campaign in nested
 * categories. A tap on a map shows it; the one left keeps its unsaved
 * changes. What is added goes to the picked category.
 */
@Composable
fun CollectionPanel(core: Core, onNewMap: () -> Unit, onClose: () -> Unit, modifier: Modifier = Modifier) {
    val view = core.collection
    val focus = LocalFocusManager.current
    // A name being typed applies first, to its category.
    val send: (Intent) -> Unit = {
        focus.clearFocus()
        core.send(it)
    }
    Column(
        modifier.background(MaterialTheme.colorScheme.surface).imePadding()
            .verticalScroll(rememberScrollState()).padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text("Collection", Modifier.weight(1f), style = MaterialTheme.typography.titleLarge)
            TextButton(
                onClick = {
                    focus.clearFocus()
                    onClose()
                },
                Modifier.testTag("collection-hide"),
            ) { Text("Close") }
        }
        if (view == null) {
            NoCollection(send)
        } else {
            Rows(view, send)
            AddToCollection(send, onNewMap)
            HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
            Picked(core, view, send)
            HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
            Whole(view, send)
        }
    }
}

@Composable
private fun NoCollection(send: (Intent) -> Unit) {
    Text(
        "A collection keeps the maps of a campaign together, in categories, to switch between them with a tap.",
        style = MaterialTheme.typography.bodyMedium,
    )
    Wide("New collection…", tag = "new-collection") { send(Intent.NewCollection) }
    Wide("Open collection…", tag = "open-collection") { send(Intent.OpenCollection) }
}

@Composable
private fun Rows(view: CollectionView, send: (Intent) -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
        view.rows.forEachIndexed { index, row ->
            RowItem(
                row,
                onPick = { send(Intent.PickCollectionRow(index.toULong())) },
                onFold = { send(Intent.FoldCollectionRow(index.toULong())) },
            )
        }
    }
}

@Composable
private fun RowItem(row: CollectionRow, onPick: () -> Unit, onFold: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    Row(
        Modifier.fillMaxWidth().padding(start = (16 * row.depth.toInt()).dp).heightIn(min = 48.dp)
            .clip(RoundedCornerShape(8.dp))
            .background(if (row.picked) colors.primary.copy(alpha = 0.14f) else Color.Transparent)
            .clickable(onClick = onPick).testTag("collection:${row.name}")
            .semantics { selected = row.current }.padding(end = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (row.category) {
            TextButton(onFold, Modifier.testTag("fold:${row.name}")) { Text(if (row.folded) "▸" else "▾") }
        }
        Text(
            row.name,
            Modifier.weight(1f).padding(start = if (row.category) 0.dp else 12.dp),
            color = when {
                row.current -> colors.primary
                row.missing -> colors.onSurfaceVariant
                else -> colors.onSurface
            },
            style = MaterialTheme.typography.titleSmall,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        Text(row.meta, color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun AddToCollection(send: (Intent) -> Unit, onNewMap: () -> Unit) {
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        OutlinedButton(onNewMap, Modifier.testTag("collection-new-map")) { Text("+ New map") }
        OutlinedButton({ send(Intent.AddOpenMapToCollection) }, Modifier.testTag("add-to-collection")) {
            Text("+ This map")
        }
        OutlinedButton({ send(Intent.AddMapsToCollection) }, Modifier.testTag("add-maps")) { Text("+ Maps…") }
        OutlinedButton({ send(Intent.AddCollectionCategory(NEW_CATEGORY)) }, Modifier.testTag("add-category")) {
            Text("+ Category")
        }
    }
}

/** What the picked category or map can do. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Picked(core: Core, view: CollectionView, send: (Intent) -> Unit) {
    if (view.categoryPicked) {
        // Anew for each category, so that a refused name makes way too.
        CommitField(
            "Name",
            view.picked,
            view.rows.indexOfFirst { it.picked }.toULong(),
            "collection-name",
            Modifier.fillMaxWidth(),
            onCommit = { core.send(Intent.RenameCollectionCategory(it)) },
        )
    } else {
        Section(view.picked)
    }
    if (!view.movable) return
    OptionMenu("In ${view.categories[view.parent.toInt()]}", view.categories, "collection-category") {
        send(Intent.MoveInCollection(it.toULong()))
    }
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        OutlinedButton({ send(Intent.StepInCollection(1)) }, Modifier.testTag("collection-up")) { Text("Up") }
        OutlinedButton({ send(Intent.StepInCollection(-1)) }, Modifier.testTag("collection-down")) { Text("Down") }
        if (view.missing) {
            OutlinedButton({ send(Intent.LocateCollectionMap) }, Modifier.testTag("collection-locate")) {
                Text("Locate…")
            }
        }
        TextButton({ send(Intent.RemoveFromCollection) }, Modifier.testTag("collection-remove")) {
            Text("Take out", color = MaterialTheme.colorScheme.error)
        }
    }
}

@Composable
private fun Whole(view: CollectionView, send: (Intent) -> Unit) {
    val unsaved = view.unsaved.toInt()
    val save = if (unsaved == 0) "Save all maps" else "Save all maps ($unsaved unsaved)"
    Wide(save, tag = "save-all", enabled = unsaved > 0) {
        send(Intent.SaveAllMaps)
    }
    Wide("Pack into one file…", tag = "pack-collection") { send(Intent.PackCollection) }
    Wide("Open collection…", tag = "open-collection") { send(Intent.OpenCollection) }
    Wide("New collection…", tag = "new-collection") { send(Intent.NewCollection) }
    TextButton({ send(Intent.CloseCollection) }, Modifier.testTag("close-collection")) { Text("Close the collection") }
}

@Composable
private fun Wide(label: String, tag: String, enabled: Boolean = true, onClick: () -> Unit) {
    OutlinedButton(onClick, Modifier.fillMaxWidth().testTag(tag), enabled) { Text(label) }
}
