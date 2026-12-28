package app.mapsloth

import android.content.Context
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.ScrollWheel
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.performMouseInput
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.pressKey
import androidx.compose.ui.test.withKeyDown
import androidx.test.core.app.ApplicationProvider
import app.mapsloth.bridge.Core
import app.mapsloth.ui.App
import app.mapsloth.ui.MapSlothTheme
import app.mapsloth.ui.screen.MapWindow
import app.mapsloth.ui.screen.moreOnPhone
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import uniffi.mapsloth_session.Intent

/** The command palette, an attached keyboard and mouse, and the S Pen's button. */
@OptIn(ExperimentalTestApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w1280dp-h800dp-land-mdpi")
class CommandsTest {
    @get:Rule val compose = createComposeRule()

    @get:Rule val tmp = TemporaryFolder()

    private lateinit var core: Core

    @Before
    fun open() {
        val files = ApplicationProvider.getApplicationContext<Context>().filesDir
        core = testCore(files, tmp.newFolder("maps"))
        compose.setContent { MapSlothTheme { App(core) } }
        press("new-map")
        press("create-map")
    }

    private fun press(tag: String) {
        compose.onNodeWithTag(tag).performClick()
        compose.waitForIdle()
    }

    private fun type(key: Key, ctrl: Boolean = false) {
        compose.onAllNodes(isRoot()).onFirst().performKeyInput {
            if (ctrl) withKeyDown(Key.CtrlLeft) { pressKey(key) } else pressKey(key)
        }
        compose.waitForIdle()
    }

    @Test
    fun theSearchFindsEveryMenuEntryByItsName() {
        // The search itself, and what gathers several commands in a panel.
        val aside = setOf("commands", "collection-panel", "map-settings", "send")
        val window = MapWindow(core) {}
        for (entry in moreOnPhone(core, window).flatMap { it.entries }.filter { it.tag !in aside }) {
            val words = entry.label.trimEnd('…').lowercase().split(' ')
            assertTrue(entry.label, core.commands.any { c -> words.all { it in c.label.lowercase() } })
        }
    }

    /** Runs the best match for [name]. */
    private fun find(name: String) {
        press("more")
        press("commands")
        compose.onNodeWithTag("command-search").performTextInput(name)
        press("command:0")
    }

    @Test
    fun thePaletteRunsToolsAndWindowCommands() {
        find("wall tool")
        assertEquals("mapsloth.wall", core.activeTool?.id)
        val below = core.switches.levelsBelow
        find("levels below")
        assertEquals(!below, core.switches.levelsBelow)
        find("theme parchment")
        assertEquals("Parchment Light", core.look.themes.single { it.chosen }.name)
        find("add a level below")
        assertEquals(2, core.levels!!.levels.size)
        find("map size")
        compose.onNodeWithTag("command-palette").assertDoesNotExist()
        compose.onNodeWithTag("map-settings-close").assertIsDisplayed()
    }

    @Test
    fun keysAreTheDesktops() {
        type(Key.W)
        assertEquals("mapsloth.wall", core.activeTool?.id)
        type(Key.Escape)
        assertEquals("mapsloth.select", core.activeTool?.id)
        val marks = core.switches.editorMarks
        type(Key.H)
        assertEquals(!marks, core.switches.editorMarks)
        type(Key.K, ctrl = true)
        compose.onNodeWithTag("command-palette").assertIsDisplayed()
    }

    @Test
    fun theWheelZoomsAtThePointer() {
        val before = core.screenPoint(0.0, 0.0)
        compose.onNodeWithTag("map").performMouseInput {
            moveTo(Offset(width / 2f, height / 2f))
            scroll(-1f, ScrollWheel.Vertical)
        }
        compose.waitForIdle()
        assertNotEquals(before, core.screenPoint(0.0, 0.0))
    }

    @Test
    fun thePensButtonHeldWhileDrawingIsTheOtherMode() {
        core.send(Intent.SelectTool("mapsloth.terrain"))
        compose.waitForIdle()
        Pen(compose).stroke(held = false)
        assertTrue(core.status, core.status.startsWith("Painted terrain"))
        Pen(compose).stroke(held = true)
        assertTrue(core.status, core.status.startsWith("Erased terrain"))
        assertNull("a held button opens no wheel", core.toolWheel)
    }
}
