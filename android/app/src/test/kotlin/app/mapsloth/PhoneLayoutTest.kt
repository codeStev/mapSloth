package app.mapsloth

import android.content.Context
import android.os.Looper
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.test.core.app.ApplicationProvider
import app.mapsloth.bridge.Core
import app.mapsloth.ui.MapSlothTheme
import app.mapsloth.ui.screen.MapScreen
import org.junit.Assert.assertEquals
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

/** The map screen on a phone held sideways (ADR-0130). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w780dp-h318dp-land-mdpi")
class PhoneLayoutTest {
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

    @Test
    fun theLibraryShowsItsAssets() {
        core.send(Intent.ImportFolder)
        core.answer(Answer.Path(File(core.folder, "art").path))
        val until = System.currentTimeMillis() + 20_000
        while (core.library?.assets?.size != 1 && System.currentTimeMillis() < until) settle()
        compose.onNodeWithText("Library").performClick()
        settle()
        compose.onNodeWithTag("asset:${core.library!!.assets.single().hash}").assertIsDisplayed()
        press("library-import")
        compose.onNodeWithTag("network-shares").assertIsDisplayed().performClick()
        settle()
        press("shares-close")
        press("library-stamps")
        compose.onNodeWithTag("stamp-search").assertIsDisplayed()
        press("library-close")
        assertEquals(false, core.libraryOpen)
    }

    private companion object {
        const val FRAMES = 6
        const val FRAME_MS = 300L
    }
}
