package app.mapsloth

import android.content.Context
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.test.core.app.ApplicationProvider
import app.mapsloth.bridge.Core
import app.mapsloth.ui.App
import app.mapsloth.ui.MapSlothTheme
import org.junit.Assert.assertEquals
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
import uniffi.mapsloth_session.Point
import java.io.File

/** The map collection (ADR-0119) on a tablet, with real files. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w1280dp-h800dp-land-mdpi")
class CollectionPanelTest {
    @get:Rule val compose = createComposeRule()

    @get:Rule val tmp = TemporaryFolder()

    private lateinit var core: Core
    private lateinit var folder: File

    @Before
    fun startACollection() {
        folder = tmp.newFolder("maps")
        core = testCore(ApplicationProvider.getApplicationContext<Context>().filesDir, folder)
        compose.setContent { MapSlothTheme { App(core) } }
        compose.onNodeWithTag("new-map").performClick()
        compose.onNodeWithTag("create-map").performClick()
        compose.onNodeWithTag("more").performClick()
        compose.onNodeWithTag("collection-panel").performClick()
        press("new-collection")
        compose.onNodeWithText("Save the collection").assertExists()
        compose.onNodeWithTag("save-confirm").performClick()
        compose.waitForIdle()
        assertTrue(File(folder, "Campaign.slothcollection").exists())
    }

    private fun press(tag: String) {
        compose.onNodeWithTag(tag).performScrollTo().performClick()
        compose.waitForIdle()
    }

    private fun newMap(name: String) {
        press("collection-new-map")
        compose.onNodeWithTag("create-map").assertIsNotEnabled()
        compose.onNodeWithTag("new-map-name").performTextReplacement(name)
        compose.onNodeWithTag("create-map").performClick()
        compose.waitForIdle()
    }

    private fun rows() = core.collection!!.rows.map { "${it.depth} ${it.name} ${it.meta}".trim() }

    @Test
    fun aTapSwitchesMapsAndKeepsUnsavedChanges() {
        newMap("gate")
        assertTrue(File(folder, "gate.slothmap").exists())
        core.send(Intent.AddLevel(below = false))
        newMap("inn")
        compose.onNodeWithTag("title").assertTextEquals("inn")
        assertEquals(listOf("0 Campaign 2 maps", "1 gate unsaved", "1 inn"), rows())
        press("collection:gate")
        assertTrue(core.questions.isEmpty())
        compose.onNodeWithTag("title").assertTextEquals("gate *")
        compose.onNodeWithTag("collection:gate").assertIsSelected()
        press("save-all")
        compose.onNodeWithTag("save-all").assertIsNotEnabled()
        compose.onNodeWithTag("title").assertTextEquals("gate")
    }

    @Test
    fun aCategoryIsNamedFoldedAndTakesMapsFromTheFolder() {
        val size = Point(5.0, 5.0)
        for (name in listOf("cave", "tower")) core.send(Intent.NewMapInCollection(name, size))
        press("collection:cave")
        press("collection-remove")
        press("collection:Campaign")
        press("add-category")
        compose.onNodeWithTag("collection-name").performScrollTo().performTextReplacement("Wilds")
        compose.onNodeWithTag("collection-name").performImeAction()
        press("add-maps")
        compose.waitUntil { compose.onAllNodesWithTag("pick-maps:cave").fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithTag("pick-maps-add").assertIsNotEnabled()
        compose.onNodeWithTag("pick-maps:cave").performClick()
        compose.onNodeWithTag("pick-maps-add").performClick()
        compose.waitForIdle()
        assertEquals(listOf("0 Campaign 2 maps", "1 Wilds 1 map", "2 cave", "1 tower"), rows())
        press("fold:Wilds")
        assertEquals(3, rows().size)
    }

    @Test
    fun aPackedCollectionUnpacksIntoAFolderOfItsOwn() {
        newMap("gate")
        core.send(Intent.AddLevel(below = false))
        compose.waitForIdle()
        compose.onNodeWithTag("collection-unsaved").performScrollTo().assertIsDisplayed()
        press("pack-collection")
        compose.onNodeWithTag("save-confirm").performClick()
        compose.waitForIdle()
        assertEquals(1, core.activities.list.first().files.size)
        press("open-collection")
        val packed = "pick-collection:Campaign (packed)"
        compose.waitUntil { compose.onAllNodesWithTag(packed).fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithTag(packed).performClick()
        compose.waitForIdle()
        assertEquals(listOf("0 Campaign 1 map", "1 gate"), rows())
        assertTrue(File(folder, "Campaign (packed)/gate.slothmap").exists())
    }

    @Test
    fun aCollectionIsClosedAndOpenedAgain() {
        press("close-collection")
        assertNull(core.collection)
        press("open-collection")
        compose.waitUntil { compose.onAllNodesWithTag("pick-collection:Campaign").fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithTag("pick-collection:Campaign").performClick()
        compose.waitForIdle()
        assertEquals(listOf("0 Campaign 0 maps"), rows())
    }
}
