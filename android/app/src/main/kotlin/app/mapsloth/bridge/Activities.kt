package app.mapsloth.bridge

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import uniffi.mapsloth_android.MapSloth
import uniffi.mapsloth_session.Activity
import uniffi.mapsloth_session.ActivitySummary
import uniffi.mapsloth_session.Intent

/** What runs in the background and how it went (ADR-0137); [send] gives the session an intent. */
class Activities(private val send: (Intent) -> Unit) {
    /** The newest first. */
    var list by mutableStateOf<List<Activity>>(emptyList())
        private set

    /** The line in the top bar (`null`: nothing to tell). */
    var summary by mutableStateOf<ActivitySummary?>(null)
        private set

    private var shown: ULong? = null

    internal fun refresh(session: MapSloth) {
        val revision = session.activitiesRevision()
        if (revision == shown) return
        shown = revision
        list = session.activities()
        summary = session.activitySummary()
    }

    /** The list was opened: its results aren't new any more. */
    fun seen() = send(Intent.ActivitiesSeen)

    /** Stops the activity [id]. */
    fun stop(id: ULong) = send(Intent.StopActivity(id))

    /** Starts the activity [id] again. */
    fun retry(id: ULong) = send(Intent.RetryActivity(id))

    /** Takes what is over off the list. */
    fun clear() = send(Intent.ClearActivities)
}
