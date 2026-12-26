package app.mapsloth.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.mapsloth.bridge.Core
import uniffi.mapsloth_session.Activity
import uniffi.mapsloth_session.ActivityState
import uniffi.mapsloth_session.ActivitySummary
import java.io.File

private val ActivityState.runs get() = this == ActivityState.RUNNING || this == ActivityState.STOPPING

/** A result's colour: done, failed or stopped. */
@Composable
private fun ActivityState.color(): Color = when (this) {
    ActivityState.RUNNING, ActivityState.STOPPING, ActivityState.DONE -> MaterialTheme.colorScheme.primary
    ActivityState.FAILED -> MaterialTheme.colorScheme.error
    ActivityState.STOPPED -> MaterialTheme.colorScheme.onSurfaceVariant
}

/** A ring while it runs ([share] of it, if that is known), a mark for how it went. */
@Composable
private fun Mark(state: ActivityState, share: Float?) {
    val size = Modifier.size(20.dp)
    if (state.runs) {
        if (share == null) {
            CircularProgressIndicator(size, strokeWidth = 3.dp)
        } else {
            CircularProgressIndicator({ share }, size, strokeWidth = 3.dp)
        }
        return
    }
    val icon = when (state) {
        ActivityState.FAILED -> AppIcons.WARNING
        ActivityState.STOPPED -> AppIcons.STOPPED
        else -> AppIcons.DONE
    }
    Icon(pathIcon(icon), contentDescription = null, size, tint = state.color())
}

/**
 * What runs in the background, or how the last of it went (ADR-0137); a
 * tap lists all of it. Nothing while there is nothing to tell. A phone
 * shows the mark alone.
 */
@Composable
fun ActivityChip(core: Core) {
    val summary = core.activities.summary ?: return
    var open by remember { mutableStateOf(false) }
    Box {
        Row(
            Modifier.clip(RoundedCornerShape(20.dp))
                .clickable(role = Role.Button) {
                    open = true
                    core.activities.seen()
                }
                .testTag("activities").semantics { contentDescription = summary.text }
                .heightIn(min = 40.dp).padding(horizontal = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Mark(summary.state, summary.share)
            if (!lowScreen()) SummaryText(summary)
        }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            ActivityList(core)
        }
    }
}

@Composable
private fun SummaryText(summary: ActivitySummary) {
    val color = if (summary.fresh) summary.state.color() else MaterialTheme.colorScheme.onSurfaceVariant
    Text(
        summary.text,
        Modifier.testTag("activity").widthIn(max = 240.dp),
        color = color,
        fontWeight = if (summary.fresh || summary.state.runs) FontWeight.SemiBold else null,
        style = MaterialTheme.typography.bodySmall,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
    )
}

/** The activities, the newest first. */
@Composable
private fun ActivityList(core: Core) {
    Column(
        Modifier.width(400.dp).padding(horizontal = 16.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text("Activity", Modifier.weight(1f), style = MaterialTheme.typography.titleMedium)
            TextButton(core.activities::clear, Modifier.testTag("activities-clear")) { Text("Clear") }
        }
        core.activities.list.forEachIndexed { index, activity ->
            if (index > 0) HorizontalDivider()
            ActivityRow(core, activity)
        }
    }
}

@Composable
private fun ActivityRow(core: Core, activity: Activity) {
    val failed = activity.state == ActivityState.FAILED
    Row(
        Modifier.fillMaxWidth().testTag("activity-row"),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Mark(activity.state, activity.share)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(activity.title, style = MaterialTheme.typography.labelLarge)
            Text(
                activity.text,
                Modifier.testTag("activity-text"),
                color = if (failed) activity.state.color() else MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodySmall,
            )
            activity.share?.takeIf { activity.state.runs }?.let { share ->
                LinearProgressIndicator({ share }, Modifier.fillMaxWidth())
            }
            ActivityActions(core, activity)
        }
    }
}

/** What can be done about it now: stop it, start it again, pass on what it wrote. */
@Composable
private fun ActivityActions(core: Core, activity: Activity) {
    val files = activity.files.map(::File)
    if (!activity.canStop && !activity.canRetry && files.isEmpty()) return
    Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        if (activity.canStop) {
            TextButton({ core.activities.stop(activity.id) }, Modifier.testTag("activity-stop")) { Text("Cancel") }
        }
        if (activity.canRetry) {
            TextButton({ core.activities.retry(activity.id) }, Modifier.testTag("activity-retry")) {
                Text("Try again")
            }
        }
        if (files.isNotEmpty()) {
            TextButton({ core.share(files) }, Modifier.testTag("activity-share")) { Text("Share…") }
        }
        files.singleOrNull()?.takeIf { it.extension == "pdf" }?.let { pdf ->
            TextButton({ core.print(pdf) }, Modifier.testTag("activity-print")) { Text("Print…") }
        }
    }
}
