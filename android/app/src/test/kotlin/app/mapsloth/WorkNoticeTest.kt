package app.mapsloth

import android.app.Notification
import android.app.NotificationManager
import android.content.Context
import android.content.Intent
import android.os.Looper
import android.os.SystemClock
import androidx.activity.ComponentActivity
import androidx.test.core.app.ApplicationProvider
import app.mapsloth.bridge.WorkNotice
import app.mapsloth.platform.SystemWorkNotice
import app.mapsloth.platform.WorkService
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import uniffi.mapsloth_session.Answer
import java.time.Duration

/** Background work goes on behind a notification (ADR-0138). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class WorkNoticeTest {
    @get:Rule val tmp = TemporaryFolder()

    private val controller = Robolectric.buildActivity(ComponentActivity::class.java).setup()
    private val activity = controller.get()
    private val notice = SystemWorkNotice(activity)
    private val service = Robolectric.buildService(WorkService::class.java).create()

    /** Hands the service what was started. */
    private fun deliver(): Intent? = shadowOf(activity).nextStartedService?.also {
        service.get().onStartCommand(it, 0, 1)
    }

    private fun shown(): List<Notification> =
        shadowOf(activity.getSystemService(NotificationManager::class.java)).allNotifications

    private fun title(n: Notification) = n.extras.getString(Notification.EXTRA_TITLE)

    @Test
    fun aRunningImportShowsHowFarItIs() {
        notice.running("Import: forest", null)
        assertNotNull(deliver())
        val foreground = shadowOf(service.get()).lastForegroundNotification
        assertEquals("Import: forest", title(foreground))
        assertTrue(foreground.extras.getBoolean(Notification.EXTRA_PROGRESS_INDETERMINATE))
        notice.running("Import: forest – 1 %", 0.01f)
        assertNull("not faster than Android shows it", deliver())
        SystemClock.setCurrentTimeMillis(SystemClock.uptimeMillis() + 1000)
        notice.running("Import: forest – 40 %", 0.4f)
        assertNotNull(deliver())
        val later = shadowOf(service.get()).lastForegroundNotification
        assertEquals(40, later.extras.getInt(Notification.EXTRA_PROGRESS))
    }

    @Test
    fun theResultIsToldOnlyWhileTheAppIsLeft() {
        notice.running("Export: Cave", null)
        deliver()
        notice.over("Export: Cave – done")
        deliver()
        assertTrue(shadowOf(service.get()).isStoppedBySelf)
        assertEquals("seen in the app", emptyList<String>(), shown().map(::title))

        SystemClock.setCurrentTimeMillis(SystemClock.uptimeMillis() + 1000)
        notice.running("Export: Cave", null)
        deliver()
        controller.pause().stop()
        notice.over("Export: Cave – done")
        deliver()
        assertEquals(listOf("Export: Cave – done"), shown().map(::title))
    }

    @Test
    fun theSessionsWorkIsTold() {
        val told = mutableListOf<String>()
        val notice = object : WorkNotice {
            override fun running(text: String, share: Float?) {
                told += "running"
            }

            override fun over(result: String?) {
                told += result.orEmpty()
            }
        }
        val files = ApplicationProvider.getApplicationContext<Context>().filesDir
        val core = testCore(files, tmp.newFolder("maps"), testOutputs(work = notice))
        core.send(uniffi.mapsloth_session.Intent.ImportFolder)
        core.answer(Answer.Path("/nowhere/forest"))
        val until = System.currentTimeMillis() + 10_000
        while (told.lastOrNull() in listOf(null, "running") && System.currentTimeMillis() < until) {
            shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(20))
        }
        assertEquals("running", told.first())
        assertEquals("Import: forest – failed", told.last())
    }
}
