package app.mapsloth

import android.content.Context
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertTextEquals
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
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import uniffi.mapsloth_session.GridKind

/** The View menu, the map's settings and the checklist. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w1280dp-h800dp-land-mdpi")
class MapSettingsTest {
    @get:Rule val compose = createComposeRule()

    @get:Rule val tmp = TemporaryFolder()

    private lateinit var core: Core

    @Before
    fun open() {
        core = testCore(ApplicationProvider.getApplicationContext<Context>().filesDir, tmp.newFolder("maps"))
        compose.setContent { MapSlothTheme { App(core) } }
        press("new-map")
        press("create-map")
    }

    private fun press(tag: String) {
        compose.onNodeWithTag(tag).performClick()
        compose.waitForIdle()
    }

    @Test
    fun cellsAreAddedAndRemovedAtASide() {
        val before = core.mapInfo!!
        press("more")
        press("map-settings")
        compose.onNodeWithTag("resize-cells").performTextReplacement("3")
        press("resize-add")
        assertEquals(before.width + 3u, core.mapInfo!!.width)
        compose.onNodeWithTag("map-size").assertTextEquals("${before.width + 3u} × ${before.height} cells")
        press("resize-remove")
        assertEquals(before.width, core.mapInfo!!.width)
        compose.onNodeWithTag("resize-cells").performTextReplacement("0")
        compose.onNodeWithTag("resize-add").assertIsNotEnabled()
    }

    @Test
    fun gridAndDarknessAreChosenByName() {
        press("more")
        press("map-settings")
        press("grid")
        compose.onNodeWithText("Hex rows (pointy tops)").performClick()
        press("darkness")
        compose.onNodeWithText("Night").performClick()
        compose.waitForIdle()
        assertEquals(GridKind.HEX_ROW, core.mapInfo!!.grid)
        assertEquals("Night", core.darknesses[core.mapInfo!!.darkness.toInt()].name)
    }

    @Test
    fun viewSwitchesFlipWhileTheMenuStaysOpen() {
        val before = core.switches
        press("view")
        press("light-preview")
        press("wall-check")
        assertEquals(!before.lightPreview, core.switches.lightPreview)
        assertEquals(!before.wallCheck, core.switches.wallCheck)
        press("light-preview")
        assertEquals(before.lightPreview, core.switches.lightPreview)
    }

    @Test
    fun theChecklistOpensBesideTheMap() {
        press("more")
        press("checklist")
        compose.onNodeWithTag("checklist-panel").assertExists()
        assertTrue(core.checklist!!.rows.isNotEmpty())
        press("checklist-close")
        compose.onNodeWithTag("checklist-panel").assertDoesNotExist()
        assertFalse(core.canUndo)
    }
}
