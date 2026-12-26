package app.mapsloth.platform

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.IBinder
import android.os.PowerManager
import app.mapsloth.R

private const val CHANNEL = "work"
private const val RUNNING = 1
private const val RESULT = 2
private const val TEXT = "text"
private const val PERCENT = "percent"
private const val END = "end"

/** The progress bar's end. */
private const val ALL = 100

/** As long as Android lets such a service run a day. */
private const val LONGEST_MS = 6 * 60 * 60 * 1000L

/**
 * Keeps the process running, and the processor awake, while the session
 * works in the background (ADR-0138). The work itself stays on the
 * session's threads. Gone when the app is swiped away, as the work is.
 */
class WorkService : Service() {
    private var awake: PowerManager.WakeLock? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val text = intent?.getStringExtra(TEXT)
        if (intent == null || intent.getBooleanExtra(END, false)) {
            end(text)
        } else {
            show(text.orEmpty(), intent.getIntExtra(PERCENT, -1))
        }
        return START_NOT_STICKY
    }

    private fun show(text: String, percent: Int) {
        val shown = notification(text).setOngoing(true).setOnlyAlertOnce(true)
            .setProgress(ALL, percent.coerceAtLeast(0), percent < 0)
            .build()
        startForeground(RUNNING, shown, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
        if (awake == null) {
            awake = getSystemService(PowerManager::class.java)
                .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "MapSloth:work")
                .apply { acquire(LONGEST_MS) }
        }
    }

    private fun end(result: String?) {
        stopForeground(STOP_FOREGROUND_REMOVE)
        if (result != null) {
            val shown = notification(result).setAutoCancel(true).build()
            getSystemService(NotificationManager::class.java).notify(RESULT, shown)
        }
        stopSelf()
    }

    private fun notification(text: String): Notification.Builder {
        val channel = NotificationChannel(CHANNEL, "Background work", NotificationManager.IMPORTANCE_LOW)
        getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
        // A tap shows the app as it is.
        val app = packageManager.getLaunchIntentForPackage(packageName)
        return Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_launcher_monochrome)
            .setContentTitle(text)
            .setContentIntent(app?.let { PendingIntent.getActivity(this, 0, it, PendingIntent.FLAG_IMMUTABLE) })
    }

    /** Android's limit for a day is used up: the work goes on only while the app is open. */
    override fun onTimeout(startId: Int, fgsType: Int) = end(null)

    override fun onDestroy() {
        awake?.takeIf { it.isHeld }?.release()
        awake = null
        super.onDestroy()
    }

    companion object {
        /** Shows that [text] runs, [share] of it done. */
        fun show(context: Context, text: String, share: Float?): Intent = Intent(context, WorkService::class.java)
            .putExtra(TEXT, text)
            .putExtra(PERCENT, share?.let { (it * ALL).toInt() } ?: -1)

        /** Ends it, telling [result] if there is one. */
        fun end(context: Context, result: String?): Intent =
            Intent(context, WorkService::class.java).putExtra(END, true).putExtra(TEXT, result)
    }
}
