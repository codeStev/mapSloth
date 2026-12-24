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
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.mapsloth.bridge.Core
import uniffi.mapsloth_session.AssetItem
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.ListRow
import uniffi.mapsloth_session.PanelEvent
import uniffi.mapsloth_session.Pixels
import uniffi.mapsloth_session.ToolPanel
import uniffi.mapsloth_session.Widget

/** A panel's parts: settings for new elements, the selection's, the footer. */
data class PanelParts(val own: List<Widget>, val selected: List<Widget>, val footer: List<Widget>)

/**
 * Splits [panel] as the designs show it, one panel at a time so the map
 * keeps its room: a tool's panel beside the rail (its settings, then the
 * selected element's section, the footer always in view); a panel that
 * is all about the selection (the Select tool's, or one shown for it) is
 * the inspector at the right.
 */
fun parts(panel: ToolPanel): PanelParts {
    val widgets = panel.panel.widgets
    val footer = panel.panel.footerFrom?.toInt()?.coerceIn(0, widgets.size) ?: widgets.size
    val selected = panel.panel.selectedFrom?.toInt()?.coerceIn(0, footer)
    // All of it is about the selection (the Select tool's): an inspector.
    return if (panel.inspects || (selected == 0 && footer == widgets.size)) {
        PanelParts(emptyList(), widgets.subList(selected ?: 0, footer), emptyList())
    } else {
        PanelParts(widgets.subList(0, footer), emptyList(), widgets.subList(footer, widgets.size))
    }
}

/**
 * Widgets of a tool's panel under [title], scrolling, with [footer] always
 * in view (ADR-0036). Every widget sends the panel event the desktop sends
 * for it, so tools behave the same in both UIs (ADR-0099).
 */
@Composable
fun PanelColumn(
    core: Core,
    title: String,
    widgets: List<Widget>,
    footer: List<Widget>,
    modifier: Modifier = Modifier,
    extra: @Composable () -> Unit = {},
) {
    val send: (PanelEvent) -> Unit = { core.send(Intent.Panel(it)) }
    // Above the on-screen keyboard, so a field being typed in stays in
    // view (scrolled to).
    Column(modifier.background(MaterialTheme.colorScheme.surface).imePadding()) {
        Column(
            Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(20.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Text(title, style = MaterialTheme.typography.titleLarge)
            widgets.forEach { WidgetView(core, it, send) }
            extra()
        }
        if (footer.isNotEmpty()) {
            HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
            Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                footer.forEach { WidgetView(core, it, send) }
            }
        }
    }
}

@Composable
private fun WidgetView(core: Core, w: Widget, send: (PanelEvent) -> Unit) {
    when (w) {
        is Widget.Caption -> Text(
            w.v1.uppercase(),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.labelSmall,
        )
        is Widget.Hint -> Text(
            w.v1,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.bodySmall,
        )
        is Widget.Menu -> Menu(w.id, null, w.options, w.selected.toInt(), send)
        is Widget.Choice -> Choice(w, send)
        is Widget.Slider -> Labelled(w.label, null) {
            Slider(
                value = w.value.toFloat(),
                onValueChange = { send(PanelEvent.Slider(w.id, it.toDouble())) },
                onValueChangeFinished = { send(PanelEvent.SliderDone(w.id)) },
                valueRange = w.min.toFloat()..w.max.toFloat().coerceAtLeast(w.min.toFloat() + 0.0001f),
                modifier = Modifier.testTag("panel:${w.id}"),
            )
        }
        is Widget.Number -> NumberView(core, w, send)
        is Widget.Button -> OutlinedButton(
            onClick = { send(PanelEvent.Button(w.id)) },
            enabled = w.enabled,
            modifier = Modifier.testTag("panel:${w.id}"),
        ) { Text(w.label) }
        is Widget.TextField -> TextFieldView(w, send)
        is Widget.Assets -> Tiles(core, w.id, w.items, w.empty, send)
        is Widget.Swatches -> Tiles(core, w.id, w.items, "", send)
        is Widget.Image -> PictureView(w.picture, w.rotation)
        is Widget.Rows -> ListView(w.id, w.rows, w.empty, send)
        is Widget.Row -> Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            w.v1.forEach { Box(Modifier.weight(1f)) { WidgetView(core, it, send) } }
        }
    }
}

/** A label above a control; [value] (e.g. a unit) in small type under it. */
@Composable
private fun Labelled(label: String, value: String?, content: @Composable () -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        if (label.isNotEmpty()) {
            Text(label, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.labelMedium)
        }
        if (!value.isNullOrEmpty()) {
            Text(value, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
        }
        content()
    }
}

@Composable
private fun Menu(id: String, label: String?, options: List<String>, selected: Int, send: (PanelEvent) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Labelled(label.orEmpty(), null) {
        Box {
            OutlinedButton(onClick = { open = true }, Modifier.fillMaxWidth().testTag("panel:$id")) {
                Text(options.getOrElse(selected) { "" }, Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text("▾")
            }
            DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
                options.forEachIndexed { i, option ->
                    DropdownMenuItem(text = { Text(option) }, onClick = {
                        open = false
                        send(PanelEvent.Menu(id, i.toULong()))
                    })
                }
            }
        }
    }
}

/** A few options as buttons side by side, two to a row (the design's). */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Choice(w: Widget.Choice, send: (PanelEvent) -> Unit) {
    Labelled(w.label, null) {
        FlowRow(
            Modifier.fillMaxWidth().testTag("panel:${w.id}"),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
            maxItemsInEachRow = 2,
        ) {
            w.options.forEachIndexed { i, option ->
                val on = i.toULong() == w.selected
                val accent = MaterialTheme.colorScheme.primary
                Box(
                    Modifier.weight(1f).height(48.dp).clip(RoundedCornerShape(10.dp))
                        .then(
                            if (on) Modifier.background(accent.copy(alpha = 0.14f))
                            else Modifier.border(1.dp, MaterialTheme.colorScheme.outline, RoundedCornerShape(10.dp)),
                        )
                        .clickable { send(PanelEvent.Menu(w.id, i.toULong())) },
                    contentAlignment = Alignment.Center,
                ) {
                    Text(option, color = if (on) accent else MaterialTheme.colorScheme.onSurface)
                }
            }
        }
    }
}

/** The shown value of a number: two decimals at most, like the desktop's. */
private fun shown(v: Double): String {
    val rounded = Math.round(v * 100.0) / 100.0
    return if (rounded == Math.floor(rounded)) rounded.toLong().toString() else rounded.toString()
}

/** A number: a slider and its value, typed in the tool's shown unit. */
@Composable
private fun NumberView(core: Core, w: Widget.Number, send: (PanelEvent) -> Unit) {
    var typing by remember(w.id) { mutableStateOf<String?>(null) }
    val focus = LocalFocusManager.current
    val done = {
        typing?.let { core.send(Intent.PanelNumber(w.id, it)) }
        typing = null
    }
    // The unit (e.g. "ft (0.25 cells)") beside the label, the field for the number.
    Labelled(w.label, w.unit) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Slider(
                value = w.value.coerceIn(w.min, w.max).toFloat(),
                onValueChange = { send(PanelEvent.Slider(w.id, it.toDouble())) },
                onValueChangeFinished = { send(PanelEvent.SliderDone(w.id)) },
                valueRange = w.min.toFloat()..w.max.toFloat().coerceAtLeast(w.min.toFloat() + 0.0001f),
                modifier = Modifier.weight(1f).testTag("panel:${w.id}"),
            )
            OutlinedTextField(
                value = typing ?: shown(w.value * w.scale),
                onValueChange = { typing = it },
                singleLine = true,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Decimal, imeAction = ImeAction.Done),
                // OK applies and leaves the field, as Enter on the desktop
                // (closing the keyboard).
                keyboardActions = KeyboardActions(onDone = {
                    done()
                    focus.clearFocus()
                }),
                modifier = Modifier.width(112.dp).onFocusChanged { if (!it.isFocused) done() },
            )
        }
    }
}

@Composable
private fun TextFieldView(w: Widget.TextField, send: (PanelEvent) -> Unit) {
    var text by remember(w.id, w.value) { mutableStateOf(w.value) }
    val focus = LocalFocusManager.current
    OutlinedTextField(
        value = text,
        onValueChange = {
            text = it
            send(PanelEvent.Text(w.id, it))
        },
        label = { Text(w.label) },
        placeholder = { Text(w.placeholder) },
        singleLine = !w.multiline,
        keyboardOptions = KeyboardOptions(imeAction = if (w.multiline) ImeAction.Default else ImeAction.Done),
        keyboardActions = KeyboardActions(onDone = {
            send(PanelEvent.TextDone(w.id, text))
            focus.clearFocus()
        }),
        modifier = Modifier.fillMaxWidth().testTag("panel:${w.id}")
            .onFocusChanged { if (!it.isFocused && text != w.value) send(PanelEvent.TextDone(w.id, text)) },
    )
}

/**
 * Assets or colours as tiles: a tap picks one (`ListPick`, as the
 * desktop's click). Thumbnails come with the library; until then a tile
 * shows its colour or caption.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Tiles(core: Core, id: String, items: List<AssetItem>, empty: String, send: (PanelEvent) -> Unit) {
    if (items.isEmpty()) {
        if (empty.isNotEmpty()) {
            Text(empty, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
        }
        return
    }
    FlowRow(
        Modifier.fillMaxWidth().testTag("panel:$id"),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        items.forEachIndexed { i, item ->
            val color = item.color?.let { Color(it.r.toInt(), it.g.toInt(), it.b.toInt(), it.a.toInt()) }
            val border = if (item.selected) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outlineVariant
            Column(
                Modifier.width(64.dp).clip(RoundedCornerShape(10.dp)).clickable { send(PanelEvent.ListPick(id, i.toULong())) },
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Box(
                    Modifier.size(56.dp).clip(RoundedCornerShape(10.dp))
                        .background(color ?: MaterialTheme.colorScheme.surfaceVariant)
                        .border(if (item.selected) 2.dp else 1.dp, border, RoundedCornerShape(10.dp)),
                    contentAlignment = Alignment.Center,
                ) {
                    val thumb = item.asset?.let { hash ->
                        remember(hash, core.thumbnails) { core.thumbnail(hash)?.bitmap() }
                    }
                    when {
                        thumb != null -> Image(thumb, contentDescription = item.caption, Modifier.size(52.dp))
                        item.adds -> Text("+", style = MaterialTheme.typography.titleLarge)
                        item.asset == null && color == null -> Text(
                            item.empty,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            style = MaterialTheme.typography.labelSmall,
                            maxLines = 2,
                        )
                    }
                }
                if (item.caption.isNotEmpty()) {
                    Text(item.caption, style = MaterialTheme.typography.labelSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
    }
}

@Composable
private fun ListView(id: String, rows: List<ListRow>, empty: String, send: (PanelEvent) -> Unit) {
    if (rows.isEmpty()) {
        Text(empty, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
        return
    }
    Column(Modifier.fillMaxWidth().testTag("panel:$id")) {
        rows.forEachIndexed { i, row ->
            Text(
                row.label,
                Modifier.fillMaxWidth().heightIn(min = 48.dp).clip(RoundedCornerShape(8.dp))
                    .background(if (row.selected) MaterialTheme.colorScheme.primary.copy(alpha = 0.14f) else Color.Transparent)
                    .clickable { send(PanelEvent.ListPick(id, i.toULong())) }
                    .padding(horizontal = 12.dp, vertical = 14.dp),
                color = if (row.selected) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface,
            )
        }
    }
}

/** A tool's picture (e.g. a door's image), turned by [rotation] degrees. */
@Composable
private fun PictureView(pixels: Pixels, rotation: Double) {
    val bitmap = remember(pixels) { pixels.bitmap() }
    Box(Modifier.fillMaxWidth().height(140.dp), contentAlignment = Alignment.Center) {
        Image(bitmap, contentDescription = null, Modifier.fillMaxHeight().rotate(rotation.toFloat()))
    }
}
