package app.mapsloth.ui

import android.content.Context
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import app.mapsloth.R
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.FileNotFoundException

/** The notices `packaging/android-licenses.sh` wrote; only release builds must have them. */
private fun notices(context: Context): List<String> = try {
    context.assets.open("licenses.txt").bufferedReader().use { it.readLines() }
} catch (_: FileNotFoundException) {
    listOf("This build comes without the libraries' licences.")
}

/** The app's version and licence, and those of the libraries in it (ADR-0057). */
@Composable
fun AboutDialog(onClose: () -> Unit) {
    val context = LocalContext.current
    val version = remember { context.packageManager.getPackageInfo(context.packageName, 0).versionName.orEmpty() }
    val lines by produceState(emptyList<String>()) {
        value = withContext(Dispatchers.IO) { notices(context) }
    }
    AlertDialog(
        onDismissRequest = onClose,
        title = { Text("${stringResource(R.string.app_name)} $version") },
        text = {
            Column {
                Text(
                    "Free software under the GNU General Public License, version 3 or later. " +
                        "Source code: github.com/codeStev/mapSloth",
                )
                Text(
                    "LIBRARIES",
                    Modifier.padding(top = 16.dp, bottom = 8.dp),
                    style = MaterialTheme.typography.labelMedium,
                )
                LazyColumn(Modifier.heightIn(max = 360.dp).testTag("licenses")) {
                    items(lines) { Text(it, style = MaterialTheme.typography.bodySmall) }
                }
            }
        },
        confirmButton = { TextButton(onClose, Modifier.testTag("close-about")) { Text("Close") } },
    )
}
