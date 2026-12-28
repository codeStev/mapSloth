package app.mapsloth

import android.content.Context
import android.os.Looper
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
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
import uniffi.mapsloth_session.Answer
import uniffi.mapsloth_session.Intent
import java.io.File

/** New maps of a chosen size, and the maps' cards. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w1280dp-h800dp-land-mdpi")
class StartScreenTest {
    @get:Rule val compose = createComposeRule()

    @get:Rule val tmp = TemporaryFolder()

    private lateinit var core: Core
    private lateinit var files: File

    @Before
    fun open() {
        files = ApplicationProvider.getApplicationContext<Context>().filesDir
        core = testCore(files, tmp.newFolder("maps"))
        compose.setContent { MapSlothTheme { App(core) } }
    }

    private fun press(tag: String) {
        compose.onNodeWithTag(tag).performClick()
        compose.waitForIdle()
    }

    private fun await(tag: String, merged: Boolean = true) = compose.waitUntil(WAIT) {
        shadowOf(Looper.getMainLooper()).idle()
        compose.onAllNodesWithTag(tag, useUnmergedTree = !merged).fetchSemanticsNodes().isNotEmpty()
    }

    @Test
    fun aNewMapHasTheSizeTyped() {
        press("new-map")
        compose.onNodeWithTag("new-map-width").performTextReplacement("0")
        compose.onNodeWithTag("create-map").assertIsNotEnabled()
        compose.onNodeWithTag("new-map-width").performTextReplacement("12")
        compose.onNodeWithTag("new-map-height").performTextReplacement("8")
        press("create-map")
        assertEquals("New map, 12 × 8 cells", core.status)
        // The next one starts from the open map's size.
        press("back")
        press("new-map")
        compose.onNodeWithTag("new-map-width").assertTextContains("12")
        compose.onNodeWithTag("new-map-height").assertTextContains("8")
    }

    @Test
    fun anEmptyLibrarySaysHowToFillIt() {
        compose.onNodeWithTag("library-empty").assertExists()
    }

    @Test
    fun aMapLeftUnsavedIsStillOpen() {
        compose.onNodeWithTag("still-open").assertDoesNotExist()
        press("new-map")
        press("create-map")
        core.send(Intent.SaveMap)
        core.answer(Answer.Path(File(core.folder, "Hall.slothmap").path))
        core.send(Intent.AddLevel(true))
        press("back")
        compose.onNodeWithTag("still-open").assertTextEquals("“Hall” is still open, with unsaved changes.")
        // Neither way back asks about the changes or drops them.
        press("back-to-map")
        press("back")
        // The cards are read in the background.
        await("map-card")
        press("map-card")
        assertTrue("nothing to answer", core.questions.isEmpty())
        assertEquals("Hall *", core.title)
    }

    @Test
    fun aSavedMapShowsItsPicture() {
        press("new-map")
        press("create-map")
        core.send(Intent.SaveMap)
        core.answer(Answer.Path(File(core.folder, "Hall.slothmap").path))
        press("back")
        await("map-picture", merged = false)
        val kept = File(files, "map-pictures").listFiles().orEmpty().single()
        assertTrue("kept for the next time", kept.length() > 0)
    }
}

private const val WAIT = 20_000L
