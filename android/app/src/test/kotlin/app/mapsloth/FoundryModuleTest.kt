package app.mapsloth

import android.content.Context
import android.os.Looper
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
import androidx.test.core.app.ApplicationProvider
import app.mapsloth.bridge.Core
import app.mapsloth.ui.MapSlothTheme
import app.mapsloth.ui.Questions
import app.mapsloth.ui.screen.MapScreen
import org.junit.Assert.assertTrue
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
import java.util.zip.ZipFile

/** The open collection as a Foundry module (ADR-0132), with real files. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w1280dp-h800dp-land-mdpi")
class FoundryModuleTest {
    @get:Rule val compose = createComposeRule()

    @get:Rule val tmp = TemporaryFolder()

    private lateinit var core: Core

    private fun settle() = repeat(FRAMES) {
        shadowOf(Looper.getMainLooper()).idle()
        compose.mainClock.advanceTimeBy(FRAME_MS)
    }

    private fun press(tag: String) {
        compose.onNodeWithTag(tag).performClick()
        settle()
    }

    private fun scrollTo(tag: String) {
        compose.mainClock.autoAdvance = true
        compose.onNodeWithTag(tag).performScrollTo()
        compose.mainClock.autoAdvance = false
        settle()
    }

    /** A new map with an unsaved level goes along. */
    private fun theCollectionIsPackaged() {
        val folder = tmp.newFolder("maps")
        core = testCore(ApplicationProvider.getApplicationContext<Context>().filesDir, folder)
        core.send(Intent.NewMap(Point(30.0, 20.0)))
        core.send(Intent.NewCollection)
        core.answer(Answer.Path(File(folder, "Campaign.slothcollection").path))
        core.send(Intent.NewMapInCollection("gate", Point(5.0, 5.0)))
        core.send(Intent.AddLevel(below = false))
        // A focused text field's cursor would keep the clock from getting idle.
        compose.mainClock.autoAdvance = false
        compose.setContent {
            MapSlothTheme {
                MapScreen(core, onBack = {})
                Questions(core)
            }
        }
        settle()
        press("more")
        // Below the others: a phone has to scroll to it.
        scrollTo("collection-panel")
        press("collection-panel")
        compose.onNodeWithTag("package-collection").performSemanticsAction(SemanticsActions.OnClick)
        settle()
        compose.onNodeWithText("1 map in one .zip file (100 px per cell)").assertExists()
        press("export-confirm")
        compose.onNodeWithText("Save the Foundry module").assertExists()
        press("save-confirm")
        val until = System.currentTimeMillis() + WAIT_MS
        while (!core.status.startsWith("Packaged 1 map into") && System.currentTimeMillis() < until) settle()
        val file = File(folder, "Exports/Campaign.zip")
        val names = ZipFile(file).use { zip -> zip.entries().asSequence().map { it.name }.toList() }
        assertTrue("$names", names.contains("mapsloth-campaign/module.json"))
        assertTrue("$names", names.count { it.startsWith("mapsloth-campaign/scenes/gate/") } > 1)
    }

    @Test
    fun aCollectionIsPackagedForFoundryOnATablet() = theCollectionIsPackaged()

    @Test
    @Config(sdk = [36], qualifiers = "w780dp-h318dp-land-mdpi")
    fun aCollectionIsPackagedForFoundryOnAPhone() = theCollectionIsPackaged()

    private companion object {
        const val FRAMES = 40
        const val FRAME_MS = 16L
        const val WAIT_MS = 20_000L
    }
}
