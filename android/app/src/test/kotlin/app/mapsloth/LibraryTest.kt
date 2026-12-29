package app.mapsloth

import android.content.Context
import android.os.Looper
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.test.core.app.ApplicationProvider
import app.mapsloth.bridge.Core
import app.mapsloth.bridge.imageFolders
import app.mapsloth.ui.App
import app.mapsloth.ui.MapSlothTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import java.io.File
import java.util.Base64

/** A red square, 64 pixels wide. */
internal const val PNG =
    "iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAYAAACqaXHeAAAAZklEQVR42u3QQREAAAQAMHGE0P+0IoezxwosunI+CwECBAgQIECAAAEC" +
        "BAgQIECAAAECBAgQIECAAAECBAgQIECAAAECBAgQIECAAAECBAgQIECAAAECBAgQIECAAAECBAgQIOC+BQbdsf8X5o7NAAAAAElFTkSu" +
        "QmCC"

/** The library sheet: a folder of images imported, browsed, and made a stamp of. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w1280dp-h800dp-land-mdpi")
class LibraryTest {
    @get:Rule val compose = createComposeRule()

    @get:Rule val tmp = TemporaryFolder()

    private lateinit var core: Core

    @Before
    fun open() {
        val shared = tmp.newFolder("maps")
        for (name in listOf("art/objects/crate", "Exports/hall/hall")) {
            val file = File(shared, "$name.png")
            file.parentFile?.mkdirs()
            file.writeBytes(Base64.getDecoder().decode(PNG))
        }
        core = testCore(ApplicationProvider.getApplicationContext<Context>().filesDir, shared)
        compose.setContent { MapSlothTheme { App(core) } }
        press("new-map")
        press("create-map")
        compose.onNodeWithText("Library").performClick()
        compose.waitForIdle()
    }

    private fun press(tag: String) {
        compose.onNodeWithTag(tag).performClick()
        compose.waitForIdle()
    }

    private fun waitUntil(done: () -> Boolean) = compose.waitUntil(20_000) {
        shadowOf(Looper.getMainLooper()).idle()
        done()
    }

    private fun importFolder() {
        press("library-import")
        press("import-folder")
        waitUntil { compose.onAllNodesWithTag("pick-folder:art").fetchSemanticsNodes().isNotEmpty() }
        press("pick-folder:art")
        waitUntil { core.library?.assets?.size == 1 }
    }

    @Test
    fun onlyFoldersWithImagesAreOffered() {
        val folders = imageFolders(core.folder, File(core.folder, "Exports"))
        assertEquals(listOf("art", "art/objects"), folders.map { it.relativeTo(core.folder).path })
    }

    @Test
    fun theLibraryIsBrowsedByPack() {
        importFolder()
        press("library-browse")
        press("filter:h:packs")
        waitUntil { core.library!!.browse.any { it.key.startsWith("p:") } }
        val pack = core.library!!.browse.first { it.key.startsWith("p:") }
        press("filter:${pack.key}")
        assertTrue(core.library!!.browse.first { it.key == pack.key }.selected)
        assertEquals(pack.label, core.library!!.filters)
        press("library-clear")
        assertEquals("", core.library!!.filters)
    }

    @Test
    fun aStampIsSavedAndPickedInItsTab() {
        importFolder()
        press("asset:${core.library!!.assets.first().hash}")
        val tap = {
            // Where it is now: panels come and go beside the map.
            val at = core.screenPoint(16.0, 6.0)
            compose.onNodeWithTag("map").performTouchInput {
                click(Offset(at.x.toFloat() * density, at.y.toFloat() * density))
            }
            compose.waitForIdle()
        }
        tap()
        compose.onNodeWithTag("tool:mapsloth.select").performScrollTo().performClick()
        compose.waitForIdle()
        tap()
        compose.onNodeWithTag("panel:stamp-name").performScrollTo().performTextReplacement("Crate")
        compose.onNodeWithTag("panel:stamp-save").performScrollTo().performClick()
        compose.waitForIdle()
        // Picked for the Stamp tool, and marked in the tab it opens the library on.
        compose.onNodeWithTag("tool:mapsloth.stamp").performScrollTo().performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Library").performClick()
        compose.waitForIdle()
        val stamp = core.stamps!!.shown.single()
        assertEquals(stamp.key, core.stamps!!.picked)
        assertEquals("Crate" to "1 object", stamp.name to stamp.contents)
        assertNotNull(core.stampThumbnail(stamp.key))
        compose.onNodeWithTag("stamp-search").performTextReplacement("altar")
        compose.waitForIdle()
        assertTrue(core.stamps!!.shown.isEmpty())
        compose.onNodeWithTag("stamp-search").performTextReplacement("crate")
        compose.waitForIdle()
        press("stamp:Crate")
        assertEquals("mapsloth.stamp", core.activeTool?.id)
    }
}
