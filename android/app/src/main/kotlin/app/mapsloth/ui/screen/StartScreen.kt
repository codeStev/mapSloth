package app.mapsloth.ui.screen

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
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
import app.mapsloth.bridge.Core
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.mapsloth_android.FolderException
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.MapCard
import uniffi.mapsloth_session.Point
import java.text.DateFormat
import java.util.Date

/** Size of a new map in cells (the desktop's default too). */
internal val NEW_MAP = Point(30.0, 20.0)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun StartScreen(core: Core, onOpen: () -> Unit) {
    var cards by remember { mutableStateOf<List<MapCard>>(emptyList()) }
    var problem by remember { mutableStateOf<String?>(null) }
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
