package app.mapsloth

import android.content.Context
import android.os.Looper
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.getBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.unit.height
import androidx.test.core.app.ApplicationProvider
import app.mapsloth.bridge.Core
import app.mapsloth.ui.MapSlothTheme
import app.mapsloth.ui.Questions
import app.mapsloth.ui.screen.MapScreen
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
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.Point
import java.io.File
import java.util.Base64

/** The pack builder (ADR-0131) on a tablet and on a phone, with real files. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w1280dp-h800dp-land-mdpi")
class PackBuilderTest {
    @get:Rule val compose = createComposeRule()

    @get:Rule val tmp = TemporaryFolder()

    private lateinit var core: Core

    @Before
    fun openTheBuilder() {
        val shared = tmp.newFolder("maps")
        for ((name, image) in listOf("art/Barrel.png" to RED, "art/Crate.png" to BLUE)) {
            val file = File(shared, name)
            file.parentFile?.mkdirs()
            file.writeBytes(Base64.getDecoder().decode(image))
        }
        core = testCore(ApplicationProvider.getApplicationContext<Context>().filesDir, shared)
        core.send(Intent.NewMap(Point(30.0, 20.0)))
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
        scrollTo("pack-builder")
        press("pack-builder")
    }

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

    private fun type(tag: String, text: String) {
        scrollTo(tag)
        compose.onNodeWithTag(tag).performTextReplacement(text)
        settle()
    }

    private fun waitUntil(what: String, done: () -> Boolean) {
        val until = System.currentTimeMillis() + 20_000
        while (!done() && System.currentTimeMillis() < until) settle()
        assertTrue("$what: ${core.pack?.note} ${core.status}", done())
    }

    private fun there(tag: String) = compose.onAllNodesWithTag(tag).fetchSemanticsNodes().isNotEmpty()

    private fun addTheFolder() {
        press("pack-folder")
        waitUntil("the folder shows") { there("pick-folder:art") }
        press("pick-folder:art")
        waitUntil("the images are there") { core.pack?.rows?.size == 2 && core.pack?.busy == false }
    }

    private fun aPackIsBuiltAndImported() {
        addTheFolder()
        press("pack-row:0")
        compose.onNodeWithTag("pack-picture").assertIsDisplayed()
        type("pack-image-name", "Old barrel")
        type("pack-image-tags", "Town, Wood")
        // Not entered with Done: another image picked, it counts all the same.
        press("pack-box:1")
        assertEquals("Old barrel", core.pack!!.rows[0].name)
        assertTrue(core.pack!!.rows[0].meta, core.pack!!.rows[0].meta.contains("Wood"))
        assertEquals(2UL, core.pack!!.picked!!.count)
        scrollTo("pack-colorable")
        press("pack-colorable")
        compose.onNodeWithTag("pack-colorable").assertIsOn()
        type("pack-new-set", "Materials")
        type("pack-new-tags", "Wood, Stone")
        scrollTo("pack-add-set")
        press("pack-add-set")
        assertEquals(listOf("Materials"), core.pack!!.tagSets.map { it.name })
        type("pack-name", "Mossy ruins")
        press("pack-save")
        compose.onNodeWithTag("save-name").assertTextContains("Mossy ruins")
        press("save-confirm")
        val file = File(core.folder, "Packs/Mossy ruins.slothpack")
        waitUntil("the pack is written") { file.exists() && core.pack?.unsaved == false }
        press("pack-close")
        core.libraryOpen = true
        core.send(Intent.Poll)
        waitUntil("the library has it") { core.library?.assets?.any { it.name == "Old barrel" } == true }
    }

    @Test
    fun aPackIsBuiltOnATablet() = aPackIsBuiltAndImported()

    @Test
    @Config(qualifiers = PHONE)
    fun aPackIsBuiltOnAPhone() = aPackIsBuiltAndImported()

    @Test
    @Config(qualifiers = PHONE)
    fun aPhoneLeavesRoomForTheImagesAndTheFields() {
        addTheFolder()
        val list = compose.onNodeWithTag("pack-rows").getBoundsInRoot().height.value
        val fields = compose.onNodeWithTag("pack-fields").getBoundsInRoot().height.value
        assertTrue("list $list, fields $fields", list > 130 && fields > 180)
        compose.onNodeWithTag("pack-save").assertIsDisplayed().assertIsEnabled()
    }

    @Test
    fun singleImagesArePickedFromTheSharedFolder() {
        press("pack-images")
        waitUntil("the images show") { there("pick-images:art/Crate.png") }
        press("pick-images:art/Crate.png")
        press("pick-images-add")
        waitUntil("the image is there") { core.pack?.rows?.map { it.name } == listOf("Crate") }
    }

    private companion object {
        const val PHONE = "w780dp-h318dp-land-mdpi"
        const val FRAMES = 20
        const val FRAME_MS = 50L

        /** Two images, 8 × 8 pixels. */
        const val RED = "iVBORw0KGgoAAAANSUhEUgAAAAgAAAAICAIAAABLbSncAAAAEUlEQVR42mM4ISeHFTEMLQkAkL9BAc9woTwAAAAASUVORK5CYII="
        const val BLUE = "iVBORw0KGgoAAAANSUhEUgAAAAgAAAAICAIAAABLbSncAAAAEUlEQVR42mOQkzuBFTEMLQkAO79BAQ68oXkAAAAASUVORK5CYII="
    }
}
