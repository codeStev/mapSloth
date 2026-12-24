package app.mapsloth

import android.content.Context
import android.os.Looper
import androidx.compose.ui.test.assertIsNotEnabled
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
import java.io.File

/** Print mode: from the levels to the PDF and the print dialog. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w1280dp-h800dp-land-mdpi")
class PrintTest {
    @get:Rule val compose = createComposeRule()

    @get:Rule val tmp = TemporaryFolder()

    private lateinit var core: Core

    private var printed: File? = null

    @Before
    fun open() {
        val files = ApplicationProvider.getApplicationContext<Context>().filesDir
        core = testCore(files, tmp.newFolder("maps"), testOutputs(printer = { printed = it }))
        compose.setContent { MapSlothTheme { App(core) } }
        press("new-map")
        // A small poster, soon written.
        compose.onNodeWithTag("new-map-width").performTextReplacement("20")
        compose.onNodeWithTag("new-map-height").performTextReplacement("15")
        press("create-map")
    }

    private fun press(tag: String) {
        compose.onNodeWithTag(tag).performClick()
        compose.waitForIdle()
    }

    private fun waitUntil(done: () -> Boolean) = compose.waitUntil(20_000) {
        shadowOf(Looper.getMainLooper()).idle()
        done()
    }

    @Test
    fun theMapIsSavedAsAPdfAndPrinted() {
        press("more")
        press("print")
        waitUntil { core.print.view?.preview != null }
        assertTrue(core.print.view!!.preview!!.joined.isNotEmpty())
        press("print-view:SHEETS")
        press("print-save")
        press("save-confirm")
        waitUntil { core.questions.isNotEmpty() }
        press("export-print")
        val pdf = checkNotNull(printed)
        assertEquals("Exports", pdf.parentFile?.name)
        assertEquals("%PDF", pdf.readBytes().decodeToString(0, 4))
        press("export-done")
        press("print-leave")
        compose.onNodeWithTag("map").assertExists()
    }

    @Test
    fun withoutALevelItSaysWhyThereIsNoPreview() {
        press("more")
        press("print")
        press("print-level:0")
        compose.onNodeWithText("Not printed").performClick()
        waitUntil { core.print.view?.error?.isNotEmpty() == true }
        compose.onNodeWithTag("print-error").assertExists()
        compose.onNodeWithTag("print-save").assertIsNotEnabled()
    }
}
