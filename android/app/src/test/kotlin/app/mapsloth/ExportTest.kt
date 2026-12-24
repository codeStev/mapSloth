package app.mapsloth

import android.content.Context
import android.os.Looper
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.test.core.app.ApplicationProvider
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
import java.io.File

/** Exports go into folders of their own, ask before replacing, and can be shared. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w1280dp-h800dp-land-mdpi")
class ExportTest {
    @get:Rule val compose = createComposeRule()

    @get:Rule val tmp = TemporaryFolder()

    private lateinit var folder: File
    private var shared = emptyList<File>()

    @Before
    fun open() {
        folder = tmp.newFolder("maps")
        val core =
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

    private fun waitFor(tag: String) = compose.waitUntil(10_000) {
        shadowOf(Looper.getMainLooper()).idle()
        compose.onAllNodesWithTag(tag).fetchSemanticsNodes().isNotEmpty()
    }

    private fun export(name: String) {
        press("export")
        compose.onNodeWithTag("export-name").performTextReplacement(name)
        press("export-confirm")
    }

    @Test
    fun whatWasWrittenIsShared() {
        export("Old mill")
        waitFor("export-share")
        press("export-share")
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
        waitFor("export-done")
        press("export-done")
        val written = File(folder, "Exports/Mill").list()!!
        assertTrue(written.contentToString(), "Mill.webp" in written)
        press("export")
        compose.onNodeWithText("WebP", substring = true).assertExists()
    }

    @Test
    fun theSameNameAsksBeforeReplacing() {
        export("Old mill")
        waitFor("export-done")
        press("export-done")
        export("Old mill")
        press("replace-files")
        waitFor("export-done")
    }

    @Test
    fun aNameNoFileCanHaveIsRefused() {
        press("export")
        compose.onNodeWithTag("export-name").performTextReplacement("../mill")
        compose.onNodeWithTag("export-confirm").assertIsNotEnabled()
    }
}
