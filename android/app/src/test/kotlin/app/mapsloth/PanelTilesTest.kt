package app.mapsloth

import android.content.Context
import android.os.Looper
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTouchInput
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
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import uniffi.mapsloth_session.AssetItem
import uniffi.mapsloth_session.Widget
import java.io.File
import java.util.Base64

/** The lists of a tool's panel (taking out, replacing) and the notes' markers. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w1280dp-h800dp-land-mdpi")
class PanelTilesTest {
    @get:Rule val compose = createComposeRule()

    @get:Rule val tmp = TemporaryFolder()

    private lateinit var core: Core

    @Before
    fun open() {
        val shared = tmp.newFolder("maps")
        for ((i, name) in listOf("crate", "barrel").withIndex()) {
            val file = File(shared, "art/$name.png")
            file.parentFile?.mkdirs()
            // Bytes after the image make it another asset.
            file.writeBytes(Base64.getDecoder().decode(PNG) + ByteArray(i))
        }
        core = testCore(ApplicationProvider.getApplicationContext<Context>().filesDir, shared)
        compose.setContent { MapSlothTheme { App(core) } }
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

    /** Imports the two images; the library stays open. */
    private fun importArt() {
        press("library")
        press("library-import")
        press("import-folder")
        waitUntil { compose.onAllNodesWithTag("pick-folder:art").fetchSemanticsNodes().isNotEmpty() }
        press("pick-folder:art")
        waitUntil { core.library?.assets?.size == 2 }
    }

    /** The assets in the panel's list [id]. */
    private fun entries(id: String): List<String> {
        val items: List<AssetItem> = core.panel!!.panel.widgets.firstNotNullOf {
            when {
                it is Widget.Assets && it.id == id -> it.items
                it is Widget.Swatches && it.id == id -> it.items
                else -> null
            }
        }
        return items.mapNotNull { it.asset }
    }

    @Test
    fun aScatterAssetIsTakenOut() {
        scrollAndPress("tool:mapsloth.scatter")
        importArt()
        val (a, b) = core.library!!.assets.map { it.hash }
        press("asset:$a")
        press("library")
        press("asset:$b")
        assertEquals(listOf(a, b), entries("mix"))
        scrollAndPress("panel-remove:mix:0")
        assertEquals(listOf(b), entries("mix"))
        compose.onNodeWithTag("panel-remove:mix:1").assertDoesNotExist()
    }

    @Test
    fun aTerrainTextureIsReplacedAndTakenOut() {
        scrollAndPress("tool:mapsloth.terrain")
        importArt()
        val (a, b) = core.library!!.assets.map { it.hash }
        press("asset:$a")
        val background = entries("background")
        assertEquals(listOf(a), background + entries("slots"))
        val list = if (background.isEmpty()) "slots" else "background"
        scrollAndPress("panel-choose:$list")
        compose.onNodeWithTag("library-slot").assertExists()
        press("asset:$b")
        assertEquals("replaced, not added", listOf(b), entries("background") + entries("slots"))
        assertEquals(null, core.slot)
        // Another one beside it can go again.
        press("library")
        press("asset:$a")
        assertEquals(listOf(a), entries("slots"))
        scrollAndPress("panel-remove:slots:0")
        assertTrue(entries("slots").isEmpty())
    }

    @Test
    fun aNoteIsMarkedOnTheMap() {
        scrollAndPress("tool:mapsloth.note")
        val at = core.screenPoint(16.0, 6.0)
        compose.onNodeWithTag("map").performTouchInput {
            click(Offset(at.x.toFloat() * density, at.y.toFloat() * density))
        }
        compose.waitForIdle()
        val note = core.notes.single()
        assertEquals("1", note.key)
        assertTrue(note.selected)
        assertEquals(core.screenPoint(16.0, 6.0).x, note.at.x, 1.0)
        scrollAndPress("tool:mapsloth.wall")
        assertFalse(core.notes.isEmpty())
        core.show(core.switches.copy(editorMarks = false))
        assertTrue(core.notes.isEmpty())
    }
}
