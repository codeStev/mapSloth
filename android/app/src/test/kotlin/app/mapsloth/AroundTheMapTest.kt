package app.mapsloth

import android.content.Context
import android.os.Looper
import androidx.activity.OnBackPressedDispatcher
import androidx.activity.compose.LocalOnBackPressedDispatcherOwner
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performMouseInput
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.text.TextLayoutResult
import androidx.test.core.app.ApplicationProvider
import app.mapsloth.bridge.Core
import app.mapsloth.ui.App
import app.mapsloth.ui.MapSlothTheme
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
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.ToolKey
import java.io.File
import java.util.Base64

/** What the desktop shows around its map, on a tablet: hints in full, the legend, files, arranging, the pointer. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w1280dp-h800dp-land-mdpi")
class AroundTheMapTest {
    @get:Rule val compose = createComposeRule()

    @get:Rule val tmp = TemporaryFolder()

    private lateinit var core: Core
    private lateinit var files: File
    private lateinit var back: OnBackPressedDispatcher

    @Before
    fun open() {
        val shared = tmp.newFolder("maps")
        File(shared, "art").mkdirs()
        File(shared, "art/crate.png").writeBytes(Base64.getDecoder().decode(PNG))
        files = ApplicationProvider.getApplicationContext<Context>().filesDir
        core = testCore(files, shared)
        compose.setContent {
            back = LocalOnBackPressedDispatcherOwner.current!!.onBackPressedDispatcher
            MapSlothTheme { App(core) }
        }
        press("new-map")
        press("create-map")
    }

    private fun press(tag: String) {
        compose.onNodeWithTag(tag).performClick()
        compose.waitForIdle()
    }

    private fun scrollAndPress(tag: String) {
        compose.onNodeWithTag(tag).performScrollTo().performClick()
        compose.waitForIdle()
    }

    private fun waitUntil(done: () -> Boolean) = compose.waitUntil(20_000) {
        shadowOf(Looper.getMainLooper()).idle()
        done()
    }

    /** Taps grid point ([x], [y]). */
    private fun tap(x: Double, y: Double) {
        val at = core.screenPoint(x, y)
        compose.onNodeWithTag("map").performTouchInput {
            click(Offset(at.x.toFloat() * density, at.y.toFloat() * density))
        }
        compose.waitForIdle()
    }

    /** Imports the image; its hash. The library stays open. */
    private fun importCrate(): String {
        press("library")
        press("library-import")
        press("import-folder")
        waitUntil { compose.onAllNodesWithTag("pick-folder:art").fetchSemanticsNodes().isNotEmpty() }
        press("pick-folder:art")
        waitUntil { core.library?.assets?.size == 1 }
        return core.library!!.assets.single().hash
    }

    private fun height(tag: String) = compose.onNodeWithTag(tag).fetchSemanticsNode().size.height

    /** How many lines the text may take (the test's text has no real size to measure). */
    private fun lines(tag: String): Int {
        val layouts = mutableListOf<TextLayoutResult>()
        compose.onNodeWithTag(tag).performSemanticsAction(SemanticsActions.GetTextLayoutResult) {
            assertTrue(it(layouts))
        }
        return layouts.single().layoutInput.maxLines
    }

    private fun shown(tag: String) = compose.onAllNodesWithTag(tag).fetchSemanticsNodes().isNotEmpty()

    @Test
    fun backClosesThePanelBeforeItLeavesTheMap() {
        press("levels")
        assertTrue(shown("levels-panel"))
        compose.runOnUiThread { back.onBackPressed() }
        compose.waitForIdle()
        assertTrue("the map stays", shown("map"))
        assertTrue("its panel closed", !shown("levels-panel"))
        compose.runOnUiThread { back.onBackPressed() }
        compose.waitForIdle()
        assertTrue("then the map is left", !shown("map"))
    }

    @Test
    fun aTapShowsAllOfTheHint() {
        scrollAndPress("tool:mapsloth.wall")
        assertEquals(2, lines("hint"))
        press("hint")
        assertEquals(Int.MAX_VALUE, lines("hint"))
        press("hint")
        assertEquals(2, lines("hint"))
    }

    @Test
    fun theLegendFoldsAndStaysSo() {
        scrollAndPress("tool:mapsloth.wall")
        tap(12.0, 8.0)
        tap(16.0, 8.0)
        core.send(Intent.ToolKey(ToolKey.Enter))
        compose.waitForIdle()
        val open = height("legend-card")
        press("legend-card")
        assertTrue(height("legend-card") < open)
        core.saveSettings()
        assertTrue(testCore(files, core.folder).legendFolded)
    }

    @Test
    fun anAssetSaysWhereItIsStored() {
        val crate = importCrate()
        compose.onNodeWithTag("asset:$crate").performTouchInput { longClick() }
        compose.waitForIdle()
        compose.onNodeWithTag("asset-files").assertExists()
        press("location-close")
        assertTrue(core.shelf.files(crate).single().file.endsWith("crate.png"))
        press("asset:$crate")
        assertEquals("Picked asset: crate", core.file!!.title)
        tap(16.0, 8.0)
        scrollAndPress("tool:mapsloth.select")
        assertNull(core.file)
        tap(16.0, 8.0)
        assertEquals("File", core.file!!.title)
        compose.onNodeWithTag("file-row").assertExists()
        press("to-front")
        press("to-back")
        assertTrue(core.selected)
    }

    @Test
    fun theLibraryKeepsItsTabAndThumbnailSize() {
        press("library")
        press("library-stamps")
        core.shelf.thumbnailSize = 140f
        core.saveSettings()
        val again = testCore(files, core.folder).shelf
        assertTrue(again.stampsTab)
        assertEquals(140f, again.thumbnailSize)
    }

    @Test
    fun pastingKnowsWhereTheMouseIs() {
        val map = compose.onNodeWithTag("map")
        map.performMouseInput {
            moveTo(center)
            moveBy(Offset(4f, 0f))
        }
        compose.waitForIdle()
        assertNotNull(core.hovered)
        map.performMouseInput { exit() }
        compose.waitForIdle()
        assertNull(core.hovered)
        tap(3.0, 3.0)
        assertNull("a finger is nowhere once it's lifted", core.hovered)
    }
}
