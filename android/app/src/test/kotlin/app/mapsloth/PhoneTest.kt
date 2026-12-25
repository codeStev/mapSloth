package app.mapsloth

import android.content.Context
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.test.core.app.ApplicationProvider
import app.mapsloth.bridge.Core
import app.mapsloth.ui.MapSlothTheme
import app.mapsloth.ui.screen.MapScreen
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.Point

/** An icon button's full width. */
private const val BUTTON = 40

/** The map on a phone held sideways. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w780dp-h318dp-land-mdpi")
class PhoneTest {
    @get:Rule val compose = createComposeRule()

    @get:Rule val tmp = TemporaryFolder()

    private lateinit var core: Core

    @Before
    fun open() {
        core = testCore(ApplicationProvider.getApplicationContext<Context>().filesDir, tmp.newFolder("maps"))
        core.send(Intent.NewMap(Point(20.0, 15.0)))
        compose.setContent { MapSlothTheme { MapScreen(core, onBack = {}) } }
        compose.onNodeWithTag("tool:mapsloth.place").performScrollTo()
        press("tool:mapsloth.place")
    }

    private fun press(tag: String) {
        compose.onNodeWithTag(tag).performClick()
        compose.waitForIdle()
    }

    private fun width(tag: String) = compose.onNodeWithTag(tag).fetchSemanticsNode().size.width

    @Test
    fun theHintLeavesRoomForTheSwitches() {
        val before = core.snapMode
        press("snap")
        assertNotEquals(before, core.snapMode)
        compose.onNodeWithTag("fit").assertIsDisplayed()
        assertEquals(BUTTON, width("fit"))
        assertTrue("the hint is folded", width("hint") <= BUTTON)
    }

    @Test
    fun aTapShowsTheHintAndFoldsItAgain() {
        press("hint")
        compose.onNodeWithTag("hint").assertTextContains("Pick an asset", substring = true)
        press("hint")
        assertEquals(BUTTON, width("fit"))
    }
}
