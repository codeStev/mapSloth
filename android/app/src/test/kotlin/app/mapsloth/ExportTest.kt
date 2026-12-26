package app.mapsloth

import android.content.Context
import android.os.Looper
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.test.core.app.ApplicationProvider
import app.mapsloth.bridge.Core
import app.mapsloth.ui.App
import app.mapsloth.ui.MapSlothTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import uniffi.mapsloth_session.ActivityState
import java.io.File

/** Exports go into folders of their own, ask before replacing, and can be shared. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w1280dp-h800dp-land-mdpi")
class ExportTest {
    @get:Rule val compose = createComposeRule()

    @get:Rule val tmp = TemporaryFolder()

    private lateinit var folder: File
    private lateinit var core: Core
    private var shared = emptyList<File>()

    @Before
    fun open() {
        folder = tmp.newFolder("maps")
        core =
            testCore(
                ApplicationProvider.getApplicationContext<Context>().filesDir,
                folder,
                testOutputs(sharer = { shared = it })
            )
        compose.setContent { MapSlothTheme { App(core) } }
        press("new-map")
        press("create-map")
    }

    private fun press(tag: String) {
        compose.onNodeWithTag(tag).performClick()
        compose.waitForIdle()
    }

    /** Waits until the export is over; it has to have worked. */
    private fun exported() {
        compose.waitUntil(10_000) {
            shadowOf(Looper.getMainLooper()).idle()
            !core.exporting
        }
        compose.waitForIdle()
        assertEquals(ActivityState.DONE, core.activities.list.first().state)
    }

    private fun export(name: String) {
        press("export")
        compose.onNodeWithTag("export-name").performTextReplacement(name)
        press("export-confirm")
    }

    @Test
    fun whatWasWrittenIsShared() {
        export("Old mill")
        exported()
        press("activities")
        press("activity-share")
        val written = File(folder, "Exports/Old mill").listFiles()!!.sorted()
        assertTrue("$written", written.any { it.name == "Old mill.json" })
        assertEquals(written, shared.sorted())
    }

    @Test
    fun theImageFormatIsChosenAndRemembered() {
        press("export")
        press("export-images")
        compose.onNodeWithText("WebP (smaller, no loss)").performClick()
        compose.onNodeWithTag("export-name").performTextReplacement("Mill")
        press("export-confirm")
        exported()
        val written = File(folder, "Exports/Mill").list()!!
        assertTrue(written.contentToString(), "Mill.webp" in written)
        press("export")
        compose.onNodeWithText("WebP", substring = true).assertExists()
    }

    @Test
    fun theSameNameAsksBeforeReplacing() {
        export("Old mill")
        exported()
        export("Old mill")
        press("replace-files")
        exported()
    }

    @Test
    fun aFailedExportSaysWhyAndCanBeTriedAgain() {
        // A file is where the export's folder belongs.
        val inTheWay = File(folder, "Exports/Old mill").apply { parentFile!!.mkdirs() }
        inTheWay.writeText("")
        export("Old mill")
        compose.waitUntil(10_000) {
            shadowOf(Looper.getMainLooper()).idle()
            core.activities.summary?.state == ActivityState.FAILED
        }
        compose.onNodeWithTag("activity", useUnmergedTree = true).assertTextContains("failed", substring = true)
        press("activities")
        assertEquals(false, core.activities.summary?.fresh)
        inTheWay.delete()
        press("activity-retry")
        exported()
        assertTrue(File(folder, "Exports/Old mill/Old mill.json").exists())
        press("activities-clear")
        compose.onNodeWithTag("activities").assertDoesNotExist()
    }

    @Test
    fun aNameNoFileCanHaveIsRefused() {
        press("export")
        compose.onNodeWithTag("export-name").performTextReplacement("../mill")
        compose.onNodeWithTag("export-confirm").assertIsNotEnabled()
    }
}
