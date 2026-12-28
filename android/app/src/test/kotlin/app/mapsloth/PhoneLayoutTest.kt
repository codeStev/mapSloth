package app.mapsloth

import android.content.Context
import android.os.Looper
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.click
import androidx.compose.ui.test.getBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.height
import androidx.compose.ui.unit.width
import androidx.test.core.app.ApplicationProvider
import app.mapsloth.bridge.Core
import app.mapsloth.ui.MapSlothTheme
import app.mapsloth.ui.MapView
import app.mapsloth.ui.screen.MapScreen
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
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
import uniffi.mapsloth_session.ToolKey
import java.io.File
import java.util.Base64

/** The map screen on a phone held sideways (ADR-0130). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w780dp-h318dp-land-mdpi")
class PhoneLayoutTest {
    @get:Rule val compose = createComposeRule()

    @get:Rule val tmp = TemporaryFolder()

    private lateinit var core: Core

    private var shown by mutableStateOf<@Composable () -> Unit>({ MapScreen(core, onBack = {}) })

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
        compose.setContent { MapSlothTheme { shown() } }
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

    private fun pickWall() {
        // Nothing has a cursor here, and scrolling needs the clock.
        compose.mainClock.autoAdvance = true
        compose.onNodeWithTag("tool:mapsloth.wall").performScrollTo()
        compose.mainClock.autoAdvance = false
        press("tool:mapsloth.wall")
    }

    @Test
    fun theLibraryShowsItsAssets() {
        core.send(Intent.ImportFolder)
        core.answer(Answer.Path(File(core.folder, "art").path))
        val until = System.currentTimeMillis() + 20_000
        while (core.library?.assets?.size != 1 && System.currentTimeMillis() < until) settle()
        compose.onNodeWithText("Library").performClick()
        settle()
        compose.onNodeWithTag("import-text").assertTextEquals("Imported 1 source, 1 new assets")
        compose.onNodeWithTag("asset:${core.library!!.assets.single().hash}").assertIsDisplayed()
        press("library-import")
        compose.onNodeWithTag("network-shares").assertIsDisplayed().performClick()
        settle()
        press("shares-close")
        press("library-stamps")
        compose.onNodeWithTag("stamp-search").assertIsDisplayed()
        press("library-close")
        assertEquals(false, core.libraryOpen)
        compose.onNodeWithText("Library").performClick()
        settle()
        compose.onNodeWithTag("import-text").assertDoesNotExist()
    }

    @Test
    fun theBarShowsHowAnImportWentAndListsItOnATap() {
        compose.onNodeWithTag("activities").assertDoesNotExist()
        core.send(Intent.ImportFolder)
        core.answer(Answer.Path(File(core.folder, "art").path))
        val until = System.currentTimeMillis() + 20_000
        while (core.importing?.running != false && System.currentTimeMillis() < until) settle()
        // The mark alone: the bar has no room for the text.
        compose.onNodeWithTag("activity", useUnmergedTree = true).assertDoesNotExist()
        compose.onNodeWithTag("activities").assertIsDisplayed()
        press("activities")
        compose.onNodeWithTag("activity-text").assertIsDisplayed().assertTextEquals("Imported 1 source, 1 new assets")
        press("activities-clear")
        compose.onNodeWithTag("activities").assertDoesNotExist()
    }

    @Test
    fun aToolsPanelFoldsAwayWhenTheMapIsTouched() {
        pickWall()
        val map = compose.onNodeWithTag("map").getBoundsInRoot()
        compose.onNodeWithTag("tool-panel").assertIsDisplayed()
        compose.onNodeWithTag("map").performTouchInput { click(centerRight - Offset(40f, 0f)) }
        settle()
        compose.onNodeWithTag("tool-panel").assertDoesNotExist()
        press("open-panel")
        compose.onNodeWithTag("tool-panel").assertIsDisplayed()
        pickWall()
        compose.onNodeWithTag("tool-panel").assertDoesNotExist()
        // Over the map, not beside it: it never moved.
        assertEquals(map, compose.onNodeWithTag("map").getBoundsInRoot())
    }

    @Test
    fun aPenOverAToolShowsItsName() {
        val pen = Pen(compose)
        val (first, second) = core.tools
        for (tool in listOf(first, second)) {
            pen.hoverOver("tool:${tool.id}")
            settle()
            compose.onNodeWithTag("hover-name").assertIsDisplayed()
            compose.onNodeWithText(tool.name).assertIsDisplayed()
        }
        pen.hoverOver("map")
        settle()
        compose.onNodeWithTag("hover-name").assertDoesNotExist()
    }

    @Test
    fun aPenOverAnIconShowsItsName() = namesShow()

    @Test
    @Config(qualifiers = "w1280dp-h800dp-land-mdpi")
    fun aPenOverAnIconShowsItsNameOnATablet() = namesShow()

    private fun namesShow() {
        val pen = Pen(compose)
        val names = listOf("back" to "Back to your maps", "more" to "More", "fit" to "Fit the map")
        for ((tag, name) in names) {
            pen.hoverOver(tag)
            settle()
            compose.onNodeWithTag("hover-name").assertIsDisplayed()
            compose.onNodeWithText(name).assertIsDisplayed()
        }
    }

    @Test
    fun theLegendLeavesTheSelectionsButtonsFree() {
        pickWall()
        for (x in listOf(12.0, 16.0)) {
            val at = core.screenPoint(x, 8.0)
            compose.onNodeWithTag("map").performTouchInput { click(Offset(at.x.toFloat(), at.y.toFloat())) }
            settle()
        }
        core.send(Intent.ToolKey(ToolKey.Enter))
        settle()
        assertTrue("the wall is selected", core.selected)
        val legend = compose.onNodeWithTag("legend-card").assertIsDisplayed().getBoundsInRoot()
        val delete = compose.onNodeWithTag("delete").assertIsDisplayed().getBoundsInRoot()
        assertTrue("$legend is below $delete", legend.top >= delete.bottom)
    }

    @Test
    fun theOtherLayoutsMapKeepsBeingDrawn() {
        var phone by mutableStateOf(true)
        shown = { if (phone) Row { MapView(core) } else Column { MapView(core) } }
        settle()
        phone = false
        settle()
        assertNotNull("the new map draws, whichever goes first", core.redraw)
        shown = {}
        settle()
        assertNull("none is there any more", core.redraw)
    }

    @Test
    fun theTopOfTheMapStaysFreeWhileDrawing() {
        pickWall()
        val at = core.screenPoint(15.0, 4.0)
        compose.onNodeWithTag("map").performTouchInput {
            click(Offset(at.x.toFloat() * density, at.y.toFloat() * density))
        }
        settle()
        val map = compose.onNodeWithTag("map").getBoundsInRoot()
        for (button in listOf("cancel", "undo-point", "done")) {
            val bounds = compose.onNodeWithTag(button).assertIsDisplayed().getBoundsInRoot()
            assertTrue("$button at $bounds", bounds.top > map.top + map.height * 0.7f)
        }
        press("done")
        compose.onNodeWithTag("cancel").assertDoesNotExist()
    }

    @Test
    fun onePanelShowsAtATime() {
        pickWall()
        press("levels")
        compose.onNodeWithTag("levels-panel").assertIsDisplayed()
        compose.onNodeWithTag("tool-panel").assertDoesNotExist()
        pickWall()
        compose.onNodeWithTag("levels-panel").assertDoesNotExist()
    }

    @Test
    fun theBarsLeaveMostOfTheScreenToTheMap() {
        val map = compose.onNodeWithTag("map").getBoundsInRoot()
        val screen = compose.onRoot().getBoundsInRoot()
        val share = (map.width * map.height.value).value / (screen.width * screen.height.value).value
        assertTrue("the map has $share of the screen", share > MAP_SHARE)
        press("more")
        press("view")
        compose.onNodeWithTag("light-preview").assertIsDisplayed()
    }

    @Test
    fun aStatusShowsWhileItIsNew() {
        core.send(Intent.AddLevel(below = false))
        settle()
        compose.onNodeWithTag("status").assertIsDisplayed()
        compose.mainClock.advanceTimeBy(STATUS_GONE_MS)
        settle()
        compose.onNodeWithTag("status").assertDoesNotExist()
    }

    @Test
    fun dialogsShowTheirButtonsAndFields() {
        press("more")
        press("export")
        for (tag in listOf("export-confirm", "export-format", "export-images", "export-resolution")) {
            compose.onNodeWithTag(tag).assertIsDisplayed()
        }
        compose.onNodeWithText("Cancel").performClick()
        settle()
        press("more")
        compose.onNodeWithTag("map-settings").performSemanticsAction(SemanticsActions.OnClick)
        settle()
        for (tag in listOf("map-settings-close", "resize-add", "grid", "darkness")) {
            compose.onNodeWithTag(tag).assertIsDisplayed()
        }
        press("map-settings-close")
    }

    private companion object {
        const val FRAMES = 6
        const val MAP_SHARE = 0.75f
        const val STATUS_GONE_MS = 7_000L
        const val FRAME_MS = 300L
    }
}
