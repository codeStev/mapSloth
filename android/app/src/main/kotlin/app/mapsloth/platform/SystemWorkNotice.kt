package app.mapsloth.platform

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.os.SystemClock
import androidx.activity.ComponentActivity
import androidx.lifecycle.Lifecycle
import app.mapsloth.bridge.WorkNotice

/** How often the notification changes at most: Android drops faster ones. */
private const val EVERY_MS = 500L

/** Keeps the app alive with [WorkService] and its notification while something runs. */
class SystemWorkNotice(private val activity: ComponentActivity) : WorkNotice {
    private var shown = false
    private var last = 0L

    override fun running(text: String, share: Float?) {
        val now = SystemClock.elapsedRealtime()
        if (shown && now - last < EVERY_MS) return
        last = now
        val intent = WorkService.show(activity, text, share)
        if (shown) {
            activity.startService(intent)
            return
        }
        askForNotifications()
        shown = try {
            activity.startForegroundService(intent)
            true
        } catch (_: IllegalStateException) {
            // Started from behind another app (an answer that came late):
            // the work runs without it, as long as Android lets it.
            false
        }
    }

    override fun over(result: String?) {
        if (!shown) return
        shown = false
        // Who is looking at the app sees it there.
        val away = !activity.lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)
        activity.startService(WorkService.end(activity, result.takeIf { away }))
    }

    /** Asks once; without it, the work runs without a notification. */
    private fun askForNotifications() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
        val permission = Manifest.permission.POST_NOTIFICATIONS
        val allowed = activity.checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED
        if (allowed || activity.shouldShowRequestPermissionRationale(permission)) return
        activity.requestPermissions(arrayOf(permission), 0)
    }
}
