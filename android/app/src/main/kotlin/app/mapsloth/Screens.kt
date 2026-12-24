package app.mapsloth

import androidx.activity.compose.BackHandler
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
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import java.text.DateFormat
import java.util.Date
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.mapsloth_session.Answer
import uniffi.mapsloth_session.Event
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.MapCard
import uniffi.mapsloth_session.PathRequest
import uniffi.mapsloth_session.Point
import uniffi.mapsloth_session.SaveChoice

/** Size of a new map in cells (the desktop's default too). */
private val NEW_MAP = Point(30.0, 20.0)

/** Before anything else: MapSloth needs all files access. */
@Composable
fun PermissionScreen(onAllow: () -> Unit) {
    Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
        Box(contentAlignment = Alignment.Center) {
            Column(
                Modifier.widthIn(max = 520.dp).padding(32.dp),
                verticalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                Text("MapSloth needs your files", style = MaterialTheme.typography.headlineSmall)
                Text(
                    "Maps and asset packs live in Documents/MapSloth, where you can copy " +
                        "them from your computer. Packs are read where they are, never " +
                        "copied, so MapSloth needs access to all files.",
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Button(onClick = onAllow, Modifier.testTag("allow-files")) {
                    Text("Allow access in Settings")
                }
            }
        }
    }
}

/** The start screen, or the open map. */
@Composable
fun App(core: Core) {
    var onMap by remember { mutableStateOf(false) }
    if (onMap) {
        MapScreen(core, onBack = { onMap = false })
    } else {
        StartScreen(core, onOpen = { onMap = true })
    }
    // A map opened by answering a question (a restored copy) is shown.
    LaunchedEffect(core.opened) { if (core.opened > 0) onMap = true }
    Questions(core)
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun StartScreen(core: Core, onOpen: () -> Unit) {
    var cards by remember { mutableStateOf<List<MapCard>>(emptyList()) }
    var problem by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(Unit) {
        withContext(Dispatchers.IO) {
            try {
                cards = core.session.mapCards(core.folder.path)
            } catch (e: Exception) {
                problem = e.message
            }
        }
    }
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text("MapSloth") },
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = MaterialTheme.colorScheme.surface,
                ),
            )
        },
        floatingActionButton = {
            ExtendedFloatingActionButton(
                onClick = {
                    core.send(Intent.NewMap(NEW_MAP))
                    onOpen()
                },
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
                    problem ?: "Documents/MapSloth · ${cards.size} maps",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Spacer(Modifier.height(16.dp))
            LazyVerticalGrid(
                columns = GridCells.Fixed(4),
                horizontalArrangement = Arrangement.spacedBy(20.dp),
                verticalArrangement = Arrangement.spacedBy(20.dp),
                contentPadding = PaddingValues(bottom = 96.dp),
            ) {
                items(cards, key = { it.path }) { card ->
                    MapCardView(card) {
                        core.open(card.path)
                        onOpen()
                    }
                }
            }
        }
    }
}

@Composable
private fun MapCardView(card: MapCard, onClick: () -> Unit) {
    val shape = RoundedCornerShape(12.dp)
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
        )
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

/** What the session asks, one at a time. */
@Composable
private fun Questions(core: Core) {
    when (val question = core.questions.firstOrNull()) {
        null -> {}
        is Event.AskSaveChanges -> AlertDialog(
            onDismissRequest = { core.answer(Answer.SaveChanges(SaveChoice.CANCEL)) },
            title = { Text("Save changes to “${question.map}”?") },
            confirmButton = {
                TextButton(onClick = { core.answer(Answer.SaveChanges(SaveChoice.SAVE)) }) {
                    Text("Save")
                }
            },
            dismissButton = {
                Row {
                    TextButton(onClick = { core.answer(Answer.SaveChanges(SaveChoice.DISCARD)) }) {
                        Text("Don't save")
                    }
                    TextButton(onClick = { core.answer(Answer.SaveChanges(SaveChoice.CANCEL)) }) {
                        Text("Cancel")
                    }
                }
            },
        )
        is Event.AskPath -> when (val request = question.v1) {
            is PathRequest.Save -> SaveDialog(core, request)
            // Exporting and image folders: phase 4; no question stays open.
            else -> LaunchedEffect(question) { core.answer(Answer.Path(null)) }
        }
        is Event.Error -> AlertDialog(
            onDismissRequest = { core.questions.removeFirstOrNull() },
            title = { Text(question.title) },
            text = { Text(question.message) },
            confirmButton = {
                TextButton(onClick = { core.questions.removeFirstOrNull() }) { Text("OK") }
            },
        )
        is Event.AskRestore -> AlertDialog(
            onDismissRequest = {},
            title = { Text("Restore unsaved changes?") },
            text = {
                val place = question.file?.let { " ($it)" }.orEmpty()
                Text(
                    "MapSloth closed without saving “${question.map}”$place. The last " +
                        "autosave is from ${question.saved}.\n\nRestore it? “Delete” deletes the autosave.",
                )
            },
            confirmButton = {
                TextButton(onClick = { core.answer(Answer.Restore(true)) }) { Text("Restore") }
            },
            dismissButton = {
                TextButton(onClick = { core.answer(Answer.Restore(false)) }) { Text("Delete") }
            },
        )
        is Event.AskImportRestricted -> AlertDialog(
            onDismissRequest = { core.answer(Answer.ImportRestricted(false)) },
            title = { Text("Packs asking not to be read") },
            text = {
                Text(
                    "The authors of these packs ask other mapping software not to read them:\n\n" +
                        question.packs.joinToString("\n") { "• $it" } +
                        "\n\nImport them anyway for your own use?",
                )
            },
            confirmButton = {
                TextButton(onClick = { core.answer(Answer.ImportRestricted(true)) }) { Text("Import anyway") }
            },
            dismissButton = {
                TextButton(onClick = { core.answer(Answer.ImportRestricted(false)) }) { Text("Cancel") }
            },
        )
        // The rest arrives with the features that ask it (phase 4).
        else -> LaunchedEffect(question) { core.questions.removeFirstOrNull() }
    }
}
