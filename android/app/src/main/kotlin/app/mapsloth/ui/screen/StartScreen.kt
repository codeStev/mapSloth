package app.mapsloth.ui.screen

import android.graphics.Bitmap
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.mapsloth.R
import app.mapsloth.bridge.Core
import app.mapsloth.ui.AboutDialog
import app.mapsloth.ui.ActivityChip
import app.mapsloth.ui.BuildsDialog
import app.mapsloth.ui.NewMapDialog
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.mapsloth_android.FolderException
import uniffi.mapsloth_session.MapCard
import java.text.DateFormat
import java.util.Date

/** Ends the title of a map with unsaved changes. */
private const val UNSAVED = " *"

/** Maps are drawn one at a time: each may take many images. */
private val DRAWING = Dispatchers.IO.limitedParallelism(1)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun StartScreen(core: Core, onOpen: () -> Unit) {
    var cards by remember { mutableStateOf<List<MapCard>>(emptyList()) }
    var problem by remember { mutableStateOf<String?>(null) }
    var creating by remember { mutableStateOf(false) }
    var about by remember { mutableStateOf(false) }
    var versions by remember { mutableStateOf(false) }
    if (about) AboutDialog { about = false }
    if (versions) BuildsDialog(core.builds) { versions = false }
    if (creating) NewMapDialog(core, onClose = { creating = false }, onCreate = onOpen)
    LaunchedEffect(Unit) {
        withContext(Dispatchers.IO) {
            try {
                cards = core.mapCards()
            } catch (e: FolderException) {
                problem = e.message
            }
        }
    }
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(R.string.app_name)) },
                actions = {
                    ActivityChip(core)
                    TextButton({ versions = true }, Modifier.testTag("versions")) { Text("Versions") }
                    TextButton({ about = true }, Modifier.testTag("about")) { Text("About") }
                },
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = MaterialTheme.colorScheme.surface,
                ),
            )
        },
        floatingActionButton = {
            ExtendedFloatingActionButton(
                onClick = { creating = true },
                containerColor = MaterialTheme.colorScheme.primary,
                contentColor = MaterialTheme.colorScheme.onPrimary,
                modifier = Modifier.testTag("new-map"),
            ) { Text("New map") }
        },
    ) { padding ->
        Column(Modifier.padding(padding).padding(horizontal = 32.dp, vertical = 24.dp)) {
            Row(verticalAlignment = Alignment.Bottom) {
                Text("Your maps", style = MaterialTheme.typography.titleLarge)
                Spacer(Modifier.padding(8.dp))
                Text(
                    problem ?: "Documents/MapSloth · ${if (cards.size == 1) "1 map" else "${cards.size} maps"}",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            // Asked again after an import.
            if (remember(core.thumbnails) { core.shelf.empty }) {
                Text(
                    "Your asset library is empty: open a map and its Library to import asset packs from " +
                        "Documents/MapSloth, any other folder or a network share.",
                    Modifier.padding(top = 8.dp).testTag("library-empty"),
                    style = MaterialTheme.typography.bodyMedium,
                )
            }
            // The open map, unless it is the new one the app starts with.
            if (core.openPath != null || core.title.endsWith(UNSAVED)) {
                OpenMap(core.title, onOpen)
            }
            Spacer(Modifier.height(16.dp))
            LazyVerticalGrid(
                columns = GridCells.Fixed(4),
                horizontalArrangement = Arrangement.spacedBy(20.dp),
                verticalArrangement = Arrangement.spacedBy(20.dp),
                contentPadding = PaddingValues(bottom = 96.dp),
            ) {
                items(cards, key = { it.path }) { card ->
                    MapCardView(core, card) {
                        // The open map is just shown again, with its changes.
                        if (card.path != core.openPath) core.open(card.path)
                        onOpen()
                    }
                }
            }
        }
    }
}

/** The map that is still open, with its unsaved changes, and the way back. */
@Composable
private fun OpenMap(title: String, onOpen: () -> Unit) {
    val name = title.removeSuffix(UNSAVED)
    val changes = if (title.endsWith(UNSAVED)) ", with unsaved changes" else ""
    Row(
        Modifier.padding(top = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text("“$name” is still open$changes.", Modifier.testTag("still-open"))
        FilledTonalButton(onOpen, Modifier.testTag("back-to-map")) { Text("Back to the map") }
    }
}

@Composable
private fun MapCardView(core: Core, card: MapCard, onClick: () -> Unit) {
    val shape = RoundedCornerShape(12.dp)
    val picture by produceState<Bitmap?>(null, card, core.thumbnails) {
        value = withContext(DRAWING) { core.mapPicture(card) }
    }
    Column(
        Modifier
            .clip(shape)
            .border(1.dp, MaterialTheme.colorScheme.outlineVariant, shape)
            .background(MaterialTheme.colorScheme.surface)
            .clickable(onClick = onClick)
            .testTag("map-card"),
    ) {
        Box(
            Modifier
                .fillMaxWidth()
                .height(120.dp)
                .background(MaterialTheme.colorScheme.surfaceVariant),
        ) {
            picture?.let {
                Image(
                    it.asImageBitmap(),
                    contentDescription = null,
                    Modifier.fillMaxSize().testTag("map-picture"),
                    contentScale = ContentScale.Crop,
                )
            }
        }
        Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(card.name, maxLines = 2, overflow = TextOverflow.Ellipsis)
            val date = DateFormat.getDateInstance(DateFormat.MEDIUM)
                .format(Date(card.modified.toLong() * 1000))
            Text(
                "${card.meta} · $date",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}
