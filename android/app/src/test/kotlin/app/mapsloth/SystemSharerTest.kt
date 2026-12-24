package app.mapsloth

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.os.Environment
import app.mapsloth.platform.GitHubBuildSource
import app.mapsloth.platform.SystemSharer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import java.io.File

/** The share sheet lends out exports, the installer gets builds, and that is all. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class SystemSharerTest {
    private val activity = Robolectric.buildActivity(Activity::class.java).setup().get()
    private val maps = File(Environment.getExternalStorageDirectory(), "Documents/MapSloth")

    private fun shared(vararg names: String): Intent {
        SystemSharer(activity).share(names.map { File(maps, it) })
        val chooser = shadowOf(activity).nextStartedActivity
        return chooser.getParcelableExtra(Intent.EXTRA_INTENT, Intent::class.java)!!
    }

    /**
     * One test: `FileProvider` keeps its folders for the whole process,
     * while Robolectric gives every test a new storage.
     */
    @Test
    fun exportsAndBuildsAreLentAndNothingElse() {
        val several = shared("Exports/mill/mill.json", "Exports/mill/mill.png")
        assertEquals(Intent.ACTION_SEND_MULTIPLE, several.action)
        assertEquals(2, several.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java)!!.size)
        assertEquals("the grant covers both", 2, several.clipData!!.itemCount)
        assertTrue(several.flags and Intent.FLAG_GRANT_READ_URI_PERMISSION != 0)

        val one = shared("Exports/mill/mill.png")
        assertEquals(Intent.ACTION_SEND, one.action)
        assertEquals("content", one.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)!!.scheme)

        // The other files lent: a downloaded build, to the installer (ADR-0115).
        GitHubBuildSource(activity).install(File(activity.cacheDir, "builds/new.apk"))
        val install = shadowOf(activity).nextStartedActivity
        assertEquals(Intent.ACTION_VIEW, install.action)
        assertEquals("content", install.data!!.scheme)
        assertTrue(install.flags and Intent.FLAG_GRANT_READ_URI_PERMISSION != 0)

        assertThrows("a map isn't an export", IllegalArgumentException::class.java) { shared("mill.slothmap") }
    }
}
