package app.mapsloth.ui

import android.text.format.Formatter
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.FilterChip
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import app.mapsloth.bridge.Build
import app.mapsloth.bridge.BuildKind
import app.mapsloth.bridge.Builds
import app.mapsloth.bridge.Fit
import kotlinx.coroutines.launch
import java.text.DateFormat
import java.time.Instant
import java.util.Date

/** *Versions* (ADR-0115): the releases and test builds, to download and install. */
@Composable
fun BuildsDialog(builds: Builds, onClose: () -> Unit) {
    val scope = rememberCoroutineScope()
    LaunchedEffect(Unit) { builds.refresh() }
    AlertDialog(
        onDismissRequest = onClose,
        title = { Text("Versions") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(
                    "Releases install as MapSloth, test builds beside it as MapSloth Test. " +
                        "Both use the maps and packs in Documents/MapSloth.",
                    style = MaterialTheme.typography.bodySmall,
                )
                KindTabs(builds)
                val found = builds.found?.filter { it.kind == builds.kind }
                val note = builds.problem ?: when {
                    found == null -> "Looking for versions…"
                    found.isEmpty() -> "There are none for Android yet."
                    else -> null
                }
                note?.let { Text(it, Modifier.testTag("builds-note")) }
                LazyColumn(
                    Modifier.heightIn(max = 400.dp).testTag("builds"),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    items(found.orEmpty(), key = { it.file }) { build ->
                        BuildRow(builds, build) { scope.launch { builds.install(build) } }
                    }
                }
            }
        },
        confirmButton = { TextButton(onClose, Modifier.testTag("close-builds")) { Text("Close") } },
    )
}

private val KIND_NAMES = mapOf(
    BuildKind.RELEASE to "Releases",
    BuildKind.DEVELOP to "Develop",
    BuildKind.PULL_REQUEST to "Pull requests",
)

/** Which builds to list. */
@Composable
private fun KindTabs(builds: Builds) {
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        KIND_NAMES.forEach { (kind, name) ->
            FilterChip(
                selected = kind == builds.kind,
                onClick = { builds.show(kind) },
                label = { Text(name) },
                modifier = Modifier.testTag("builds-${kind.name.lowercase()}"),
            )
        }
    }
}

/** One build: what it is, whether it can be installed, and its button. */
@Composable
private fun BuildRow(builds: Builds, build: Build, onInstall: () -> Unit) {
    val context = LocalContext.current
    Column {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(title(build))
                val date = DateFormat.getDateTimeInstance(DateFormat.MEDIUM, DateFormat.SHORT)
                    .format(Date.from(Instant.parse(build.published)))
                Text(
                    "${build.version} · $date · ${Formatter.formatShortFileSize(context, build.bytes)}",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                refusal(build)?.let { Text(it, style = MaterialTheme.typography.bodySmall) }
            }
            OutlinedButton(
                onClick = onInstall,
                Modifier.testTag("install-${build.file}"),
                enabled = build.fit == Fit.READY && builds.loading == null,
            ) { Text(if (build.fit == Fit.INSTALLED) "Installed" else "Install") }
        }
        if (builds.loading == build) LinearProgressIndicator({ builds.progress }, Modifier.fillMaxWidth())
    }
}

/** What [build] is: a release, `develop` at a commit, or the feature branch it tries out. */
private fun title(build: Build): String = when {
    !build.test -> "MapSloth ${build.version}"
    build.branch == null -> "Develop ${build.commit}"
    else -> "${build.branch} (${build.commit})"
}

/** Why Android would refuse [build], and what helps. */
private fun refusal(build: Build): String? {
    val app = if (build.test) "MapSloth Test" else "MapSloth"
    val uninstall = "Uninstall $app first; that deletes its settings and stamps, not your maps."
    return when (build.fit) {
        Fit.OLDER -> "Older than the installed version. $uninstall"
        Fit.OTHER_KEY -> "The installed MapSloth is an old test build. $uninstall"
        Fit.READY, Fit.INSTALLED -> null
    }
}
