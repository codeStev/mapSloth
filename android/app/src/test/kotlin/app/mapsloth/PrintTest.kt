package app.mapsloth

import android.content.Context
import android.os.Looper
import android.print.PrintAttributes
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipe
import androidx.test.core.app.ApplicationProvider
import app.mapsloth.bridge.Core
import app.mapsloth.bridge.PrintPaper
import app.mapsloth.platform.attributes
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

/** Print mode: from the levels to the PDF and the print dialog. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w1280dp-h800dp-land-mdpi")
class PrintTest {
    @get:Rule val compose = createComposeRule()

    @get:Rule val tmp = TemporaryFolder()

    private lateinit var core: Core

    private var printed: File? = null

    private var paper: PrintPaper? = null

    @Before
    fun open() {
        val files = ApplicationProvider.getApplicationContext<Context>().filesDir
        core = testCore(
            files, tmp.newFolder("maps"),
            testOutputs(printer = { pdf, on ->
                printed = pdf
                paper = on
            })
        )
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
        waitUntil { core.activities.summary?.state == ActivityState.DONE }
        compose.waitForIdle()
        press("activities")
        press("activity-print")
        val pdf = checkNotNull(printed)
        assertEquals("Exports", pdf.parentFile?.name)
        assertEquals("%PDF", pdf.readBytes().decodeToString(0, 4))
        press("activities-clear")
        press("print-leave")
        compose.onNodeWithTag("map").assertExists()
    }

    @Test
    fun thePrintDialogOpensWithThePaperChosen() {
        press("more")
        press("print")
        waitUntil { preview() != null }
        press("print-now")
        waitUntil { printed != null }
        assertEquals("%PDF", printed!!.readBytes().decodeToString(0, 4))
        assertEquals(PrintPaper(210.0, 297.0, twoSided = false, shortEdge = false), paper)
        val chosen = attributes(paper)
        assertEquals(PrintAttributes.MediaSize.ISO_A4, chosen.mediaSize)
        assertEquals(PrintAttributes.DUPLEX_MODE_NONE, chosen.duplexMode)
        // Nothing to answer: the app shows print mode as before.
        assertTrue(core.questions.isEmpty())
    }

    private fun preview() = core.print.view?.takeIf { !it.busy }?.preview

    @Test
    fun aLevelIsMovedAndTurnedOnThePoster() {
        press("more")
        press("print")
        waitUntil { preview() != null }
        val start = preview()!!.joined.first().places.first()
        press("print-turn-level:${start.level}")
        waitUntil { preview() != null }
        // The other way round, it may not fit onto the poster suggested.
        if (preview()!!.byHand) press("print-arrange")
        waitUntil { preview()?.byHand == false }
        // Plenty of room on a larger poster.
        press("print-poster")
        compose.onNodeWithText("A0").performClick()
        waitUntil { preview()?.joined?.first()?.title == "Poster: A0" }
        compose.onNodeWithTag("print-place:${start.level}").performTouchInput {
            swipe(center, center + Offset(120f, 90f))
        }
        waitUntil { preview()?.byHand == true }
        val moved = preview()!!.joined.first().places.first().corner
        assertTrue("$moved", moved.x > 0.0 && moved.y > 0.0)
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
