package app.mapsloth.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.mapsloth.bridge.Core
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.PackEdit
import uniffi.mapsloth_session.PackForm
import uniffi.mapsloth_session.PackFormat
import uniffi.mapsloth_session.PackPicked
import uniffi.mapsloth_session.PackRow
import uniffi.mapsloth_session.PackTagSet
import uniffi.mapsloth_session.PackView

/**
 * The pack builder (ADR-0131): the pack's images at the left, what is
 * picked and the pack itself at the right.
 */
@Composable
fun PackBuilderDialog(core: Core) {
    LaunchedEffect(Unit) { core.send(Intent.OpenPackBuilder) }
    val pack = core.pack ?: return
    val focus = LocalFocusManager.current
    val typed = remember { Typed() }
    // What is typed applies before anything else happens: a button doesn't take the focus.
    val send: (Intent) -> Unit = { intent ->
        typed.apply()
        focus.clearFocus()
        core.send(intent)
    }
    RoomyDialog(
        if (pack.unsaved) "Pack builder · unsaved" else "Pack builder",
        "pack-close",
        {
            typed.apply()
            core.buildingPack = false
        },
        actions = { Actions(pack, send) },
    ) {
        Progress(pack)
        Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            Images(pack, send)
            Column(
                Modifier.weight(1f).fillMaxHeight().verticalScroll(rememberScrollState()).testTag("pack-fields"),
                Arrangement.spacedBy(8.dp),
            ) {
                CompositionLocalProvider(LocalTyped provides typed) {
                    PickedImages(core, pack, send)
                    AboutThePack(pack.form) { core.send(Intent.SetPackForm(it)) }
                    TagSets(pack.tagSets, send)
                }
            }
        }
    }
}

@Composable
private fun RowScope.Actions(pack: PackView, send: (Intent) -> Unit) {
    var menu by remember { mutableStateOf(false) }
    // Saved, the pack comes into the library too, unless it is only to be passed on.
    Button({ send(Intent.SavePack(PackFormat.SLOTH, true)) }, Modifier.testTag("pack-save"), enabled = !pack.busy) {
        Text("Save")
    }
    Box {
        NamedIconButton("More", AppIcons.MORE, { menu = true }, Modifier.testTag("pack-more"))
        MenuEntries(
            listOf(
                MenuEntry("pack-save-only", "Save, not into my library", !pack.busy) {
                    send(Intent.SavePack(PackFormat.SLOTH, false))
                },
                MenuEntry("pack-dungeondraft", "Save for Dungeondraft…", !pack.busy) {
                    send(Intent.SavePack(PackFormat.DUNGEONDRAFT, false))
                },
                MenuEntry("pack-new", "New pack", !pack.busy) { send(Intent.NewPack) },
                MenuEntry("pack-open", "Open a pack…", !pack.busy) { send(Intent.OpenPack) },
            ),
            menu,
        ) { menu = false }
    }
}

@Composable
private fun Progress(pack: PackView) {
    Text(
        pack.note,
        Modifier.padding(horizontal = 8.dp).testTag("pack-note"),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        style = MaterialTheme.typography.bodySmall,
        maxLines = 2,
        overflow = TextOverflow.Ellipsis,
    )
    if (!pack.busy) return
    val share = pack.share
    if (share == null) {
        LinearProgressIndicator(Modifier.fillMaxWidth())
    } else {
        LinearProgressIndicator({ share }, Modifier.fillMaxWidth())
    }
}

@Composable
private fun RowScope.Images(pack: PackView, send: (Intent) -> Unit) {
    Column(Modifier.weight(1f).fillMaxHeight()) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedButton({ send(Intent.AddPackImages) }, Modifier.testTag("pack-images"), enabled = !pack.busy) {
                Text("Images…")
            }
            OutlinedButton({ send(Intent.AddPackFolder) }, Modifier.testTag("pack-folder"), enabled = !pack.busy) {
                Text("Folder…")
            }
            val all = pack.rows.isNotEmpty() && pack.rows.all { it.picked }
            TextButton(
                { send(Intent.PickPackImages(!all)) },
                Modifier.testTag("pack-pick-all"),
                enabled = pack.rows.isNotEmpty(),
            ) { Text(if (all) "None" else "All ${pack.rows.size}", maxLines = 1) }
        }
        LazyColumn(Modifier.weight(1f).testTag("pack-rows")) {
            itemsIndexed(pack.rows) { index, row -> ImageRow(index, row, send) }
        }
    }
}

/** An image: a tap picks it alone, its box adds it to the picked ones. */
@Composable
private fun ImageRow(index: Int, row: PackRow, send: (Intent) -> Unit) {
    val colors = MaterialTheme.colorScheme
    Row(
        Modifier.fillMaxWidth()
            .background(if (row.picked) colors.secondaryContainer else colors.surface)
            .clickable { send(Intent.PickPackImage(index.toULong(), false)) }
            .semantics { selected = row.picked }
            .testTag("pack-row:$index"),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Checkbox(row.picked, { send(Intent.PickPackImage(index.toULong(), true)) }, Modifier.testTag("pack-box:$index"))
        Column(Modifier.weight(1f)) {
            Text(row.name, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(
                row.meta,
                color = colors.onSurfaceVariant,
                style = MaterialTheme.typography.bodySmall,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
private fun ColumnScope.PickedImages(core: Core, pack: PackView, send: (Intent) -> Unit) {
    val picked = pack.picked
    if (picked == null) {
        Section("Picked images")
        Small("Tap an image to name and tag it. The boxes pick several, to change them together.")
        return
    }
    Section(if (picked.count == 1UL) "Picked image" else "${picked.count} picked images")
    // Anew for each choice of images: what was typed belongs to the ones before.
    val which = pack.rows.withIndex().filter { it.value.picked }.map { it.index }.hashCode().toUInt().toULong()
    val edit: (PackEdit) -> Unit = { core.send(Intent.EditPackImages(it)) }
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        core.packPicture?.let { pixels ->
            val picture = remember(pixels) { pixels.bitmap() }
            Image(picture, null, Modifier.size(96.dp).testTag("pack-picture"), contentScale = ContentScale.Fit)
        }
        Column(Modifier.weight(1f), Arrangement.spacedBy(4.dp)) {
            picked.name?.let { name ->
                CommitField("Name", name, which, "pack-image-name", Modifier.fillMaxWidth()) { edit(PackEdit.Name(it)) }
            }
            CommitField("Tags, with commas", picked.tags, which, "pack-image-tags", Modifier.fillMaxWidth()) {
                edit(PackEdit.Tags(it))
            }
        }
    }
    Kind(pack, picked, send)
}

@Composable
private fun Kind(pack: PackView, picked: PackPicked, send: (Intent) -> Unit) {
    val category = picked.category?.let { pack.categories[it.toInt()] } ?: "Different kinds"
    OptionMenu(category, pack.categories, "pack-category") {
        send(Intent.EditPackImages(PackEdit.Category(it.toULong())))
    }
    Check("Colorable", picked.colorable, "pack-colorable") { send(Intent.EditPackImages(PackEdit.Colorable(it))) }
    Check("Hangs on walls", picked.wallMounted, "pack-wall-mounted") {
        send(Intent.EditPackImages(PackEdit.WallMounted(it)))
    }
    if (picked.count > 1UL) Small("Changes go to all of them. The tags are the ones all have; other tags stay.")
    TextButton({ send(Intent.EditPackImages(PackEdit.Remove)) }, Modifier.testTag("pack-remove")) {
        Text("Take out of the pack", color = MaterialTheme.colorScheme.error)
    }
}

@Composable
private fun AboutThePack(form: PackForm, onChange: (PackForm) -> Unit) {
    Section("The pack")
    val wide = Modifier.fillMaxWidth()
    CommitField("Name", form.name, 0UL, "pack-name", wide) { onChange(form.copy(name = it)) }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        CommitField("Version", form.version, 0UL, "pack-version", Modifier.width(96.dp)) {
            onChange(form.copy(version = it))
        }
        CommitField("Author", form.author, 0UL, "pack-author", Modifier.weight(1f)) {
            onChange(form.copy(author = it))
        }
    }
    CommitField("License in a few words", form.license, 0UL, "pack-license", wide) {
        onChange(form.copy(license = it))
    }
    CommitField("The license's page", form.licenseUrl, 0UL, "pack-license-url", wide) {
        onChange(form.copy(licenseUrl = it))
    }
    Check("Maps made with it may be sold", form.commercialMaps, "pack-commercial") {
        onChange(form.copy(commercialMaps = it))
    }
    Check("Maps may be exported to a VTT (baked into the image)", form.vttExportBaked, "pack-vtt") {
        onChange(form.copy(vttExportBaked = it))
    }
    Check("Its images may go into shared files as they are", form.embedInSharedFiles, "pack-embed") {
        onChange(form.copy(embedInSharedFiles = it))
    }
    Check("The pack may be passed on", form.redistribution, "pack-redistribution") {
        onChange(form.copy(redistribution = it))
    }
}

@Composable
private fun TagSets(sets: List<PackTagSet>, send: (Intent) -> Unit) {
    Section("Tag sets")
    Small("Tags that belong together, to browse by. A set without tags goes.")
    for (set in sets) {
        CommitField(set.name, set.tags, 0UL, "pack-set:${set.name}", Modifier.fillMaxWidth()) {
            send(Intent.SetPackTagSet(set.name, it))
        }
    }
    var name by remember { mutableStateOf("") }
    var tags by remember { mutableStateOf("") }
    NewSetField("New set", name, "pack-new-set") { name = it }
    NewSetField("Its tags, with commas", tags, "pack-new-tags") { tags = it }
    OutlinedButton(
        {
            send(Intent.SetPackTagSet(name, tags))
            name = ""
            tags = ""
        },
        Modifier.testTag("pack-add-set"),
        enabled = name.isNotBlank() && tags.isNotBlank(),
    ) { Text("Add the set") }
}

/** A field whose text counts while it is typed: **Add the set** waits for it. */
@Composable
private fun NewSetField(label: String, value: String, tag: String, onChange: (String) -> Unit) = OutlinedTextField(
    value,
    onChange,
    Modifier.fillMaxWidth().testTag(tag),
    label = { Text(label) },
    singleLine = true,
)

@Composable
private fun Check(label: String, on: Boolean, tag: String, onChange: (Boolean) -> Unit) {
    Row(
        Modifier.fillMaxWidth().testTag(tag).toggleable(on, role = Role.Checkbox, onValueChange = onChange)
            .padding(vertical = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Checkbox(on, onCheckedChange = null)
        Text(label)
    }
}

@Composable
private fun Small(text: String) {
    Text(text, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
}
