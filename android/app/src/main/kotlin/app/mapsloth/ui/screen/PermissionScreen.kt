package app.mapsloth.ui.screen

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp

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
