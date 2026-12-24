package app.mapsloth.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.mapsloth.bridge.Core
import uniffi.mapsloth_session.FilterRow
import uniffi.mapsloth_session.Intent

/** The library's categories, packs, tag sets and tags: a tap narrows to one, another drops it. */
@Composable
fun BrowseTree(core: Core, rows: List<FilterRow>, modifier: Modifier = Modifier) {
    LazyColumn(modifier.testTag("browse-tree")) {
        items(rows) { BrowseRow(core, it) }
    }
}

@Composable
private fun BrowseRow(core: Core, row: FilterRow) {
    val color = MaterialTheme.colorScheme.run { if (row.selected) tertiary else onSurface }
    Row(
        Modifier.fillMaxWidth().testTag("filter:${row.key}")
            .clickable { core.send(Intent.PickFilter(row.key)) }
            .heightIn(min = 48.dp).padding(start = 16.dp * row.depth.toInt()),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (row.expandable) {
            TextButton({ core.send(Intent.ToggleFilter(row.key)) }, Modifier.testTag("filter-open:${row.key}")) {
                Text(if (row.expanded) "▾" else "▸")
            }
        }
        Text(row.label, Modifier.weight(1f), color = color, maxLines = 1, overflow = TextOverflow.Ellipsis)
        row.count?.let {
            Text(
                "$it",
                Modifier.padding(horizontal = 8.dp),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodySmall,
            )
        }
    }
}
