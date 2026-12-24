package app.mapsloth

import android.content.Context
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performScrollTo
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

/** The levels panel: fields apply when left, to what they belong to. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w1280dp-h800dp-land-mdpi")
class LevelsPanelTest {
    @get:Rule val compose = createComposeRule()

    @get:Rule val tmp = TemporaryFolder()

    private lateinit var core: Core

    @Before
    fun open() {
        core = testCore(ApplicationProvider.getApplicationContext<Context>().filesDir, tmp.newFolder("maps"))
        compose.setContent { MapSlothTheme { App(core) } }
        compose.onNodeWithTag("new-map").performClick()
        compose.onNodeWithTag("create-map").performClick()
        compose.onNodeWithTag("levels").performClick()
        compose.waitForIdle()
    }

    private fun press(tag: String) {
        compose.onNodeWithTag(tag).performScrollTo().performClick()
        compose.waitForIdle()
    }

    private fun type(tag: String, text: String) =
        compose.onNodeWithTag(tag).performScrollTo().performTextReplacement(text)

    @Test
    fun doneRenamesTheLevelInOneUndoStep() {
        type("level-name", "Tavern")
        compose.onNodeWithTag("level-name").performImeAction()
        compose.onNodeWithTag("level", useUnmergedTree = true).assertTextEquals("Tavern")
        compose.onNodeWithTag("undo").performClick()
        assertFalse(core.canUndo)
    }

    @Test
    fun aNameBeingTypedAppliesToItsLevelBeforeAnotherShows() {
        press("add-level")
        type("level-name", "Attic")
        press("level:0")
        assertEquals("Attic", core.levels!!.levels.first().name)
        assertEquals(0uL, core.levels!!.levels.single { it.current }.index)
    }

    @Test
    fun aRefusedHeightShowsTheValueAgain() {
        val before = core.levels!!.level.height
        type("level-height", "high")
        compose.onNodeWithTag("level-height").performImeAction()
        compose.waitForIdle()
        compose.onNodeWithTag("level-height").assertTextContains(before)
    }

    @Test
    fun theEyeHidesALayerWithoutPickingIt() {
        val layer = core.levels!!.layers.first { !it.target }
        compose.onNodeWithContentDescription("Hide ${layer.name}").performClick()
        compose.onNodeWithContentDescription("Show ${layer.name}").assertExists()
        assertFalse(core.levels!!.layers.single { it.id == layer.id }.target)
        compose.onNodeWithTag("layer-lock:${layer.name}").performClick()
        compose.onNodeWithContentDescription("Unlock ${layer.name}").assertExists()
        assertTrue(core.levels!!.layers.single { it.id == layer.id }.locked)
    }

    @Test
    fun theLastLevelStays() {
        compose.onNodeWithTag("remove-level").performScrollTo().assertIsNotEnabled()
        press("add-level")
        compose.onNodeWithTag("remove-level").performScrollTo().assertIsEnabled()
    }
}
