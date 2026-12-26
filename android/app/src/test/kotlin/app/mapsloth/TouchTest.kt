package app.mapsloth

import android.content.Context
import android.os.Looper
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.test.core.app.ApplicationProvider
import app.mapsloth.bridge.Core
import app.mapsloth.ui.MapSlothTheme
import app.mapsloth.ui.screen.MapScreen
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import uniffi.mapsloth_session.Answer
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.Point
import java.io.File
import java.util.Base64

/** Working on the map with the fingers alone (ADR-0139), on a phone and a tablet. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w780dp-h318dp-land-mdpi")
class TouchTest {
    @get:Rule val compose = createComposeRule()

    @get:Rule val tmp = TemporaryFolder()

    private lateinit var core: Core

    @Before
    fun open() {
        val shared = tmp.newFolder("maps")
        val file = File(shared, "art/objects/crate.png")
        file.parentFile?.mkdirs()
        file.writeBytes(Base64.getDecoder().decode(PNG))
        core = testCore(ApplicationProvider.getApplicationContext<Context>().filesDir, shared)
        core.send(Intent.NewMap(Point(30.0, 20.0)))
        // A focused text field's cursor would keep the clock from getting idle.
        compose.mainClock.autoAdvance = false
        compose.setContent { MapSlothTheme { MapScreen(core, onBack = {}) } }
        settle()
    }

    private fun settle() = repeat(FRAMES) {
        shadowOf(Looper.getMainLooper()).idle()
        compose.mainClock.advanceTimeBy(FRAME_MS)
    }

    private fun press(tag: String) {
        compose.onNodeWithTag(tag).performClick()
        settle()
    }

    private fun tool(id: String) {
        core.send(Intent.SelectTool(id))
        settle()
    }

    /** Taps the cell in column [x] of the map's middle row (panels move the map on the screen). */
    private fun tap(x: Double) {
        val at = core.screenPoint(x, ROW)
        compose.onNodeWithTag("map").performTouchInput { click(Offset(at.x.toFloat(), at.y.toFloat())) }
        settle()
    }

    /** Whether a finger's stroke [later] ms after the pen paints; else it moved the map. */
    private fun paints(later: Long): Boolean {
        core.send(Intent.Undo)
        val before = core.screenPoint(0.0, 0.0)
        Pen(compose).finger(later)
        settle()
        val painted = core.status.startsWith("Painted terrain")
        if (!painted) assertNotEquals("the map moved", before, core.screenPoint(0.0, 0.0))
        return painted
    }

    @Test
    fun aFingerPaintsAgainOnceThePenIsAway() {
        tool("mapsloth.terrain")
        assertTrue("before any pen", paints(0))
        Pen(compose).stroke(held = false)
        settle()
        assertTrue(core.status, core.status.startsWith("Painted terrain"))
        assertFalse("the hand that holds the pen", paints(PALM_MS))
        assertTrue("a finger later on", paints(AWAY_MS))
    }

    @Test
    fun onlyThePenDrawsIfChosen() {
        tool("mapsloth.terrain")
        press("more")
        press("view")
        // Below the fold on a phone.
        compose.onNodeWithTag("pen-only").performSemanticsAction(SemanticsActions.OnClick)
        settle()
        assertTrue(core.touch.penOnly)
        assertFalse(paints(AWAY_MS))
        core.touch.drawWithPenOnly(false)
        assertTrue(paints(AWAY_MS))
    }

    private fun aStampFromTwoCrates() {
        core.send(Intent.ImportFolder)
        core.answer(Answer.Path(File(core.folder, "art").path))
        press("library")
        val until = System.currentTimeMillis() + IMPORT_MS
        while (core.library?.assets?.size != 1 && System.currentTimeMillis() < until) settle()
        press("asset:${core.library!!.assets.single().hash}")
        tap(LEFT)
        tap(RIGHT)
        tool("mapsloth.select")
        tap(LEFT)
        assertEquals("1 object selected", core.status)
        press("touch-switch")
        tap(RIGHT)
        assertEquals("2 objects selected", core.status)

        press("tool:mapsloth.stamp")
        assertFalse("another tool starts without it", core.touch.other)
        compose.onNodeWithTag("panel:stamp-save").assertIsDisplayed()
        compose.onNodeWithTag("panel:stamp-name").performTextInput("Crates")
        settle()
        press("panel:stamp-save")
        assertEquals("Saved stamp “Crates” – tap the map to place it", core.status)
        tap(BETWEEN)
        assertTrue(core.status, core.status.startsWith("Stamped “Crates”"))
    }

    @Test
    fun theSelectionBecomesAStamp() = aStampFromTwoCrates()

    @Test
    @Config(qualifiers = "w1280dp-h800dp-land-mdpi")
    fun theSelectionBecomesAStampOnATablet() = aStampFromTwoCrates()

    private companion object {
        const val FRAMES = 6
        const val FRAME_MS = 300L
        const val IMPORT_MS = 20_000
        const val PALM_MS = 500L
        const val AWAY_MS = 5_000L

        /** Where the crates stand and the stamp goes, in cells. */
        const val ROW = 10.5
        const val LEFT = 12.5
        const val BETWEEN = 15.5
        const val RIGHT = 18.5
    }
}
