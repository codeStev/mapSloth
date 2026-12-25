package app.mapsloth

import android.content.Context
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.test.core.app.ApplicationProvider
import app.mapsloth.bridge.mapFile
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
import java.io.File

/** Saving asks for a name and never replaces a map unasked. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w1280dp-h800dp-land-mdpi")
class SaveDialogTest {
    @get:Rule val compose = createComposeRule()

    @get:Rule val tmp = TemporaryFolder()

    private lateinit var folder: File

    @Before
    fun open() {
        folder = tmp.newFolder("maps")
        File(folder, "Untitled map.slothmap").writeText("another map")
        val core = testCore(ApplicationProvider.getApplicationContext<Context>().filesDir, folder)
        compose.setContent { MapSlothTheme { App(core) } }
        press("new-map")
        press("create-map")
    }

    private fun press(tag: String) {
        compose.onNodeWithTag(tag).performClick()
        compose.waitForIdle()
    }

    /** The files there; the folder for mods is beside them (ADR-0135). */
    private fun names() = folder.listFiles()!!.filter { it.isFile }.map { it.name }.sorted()

    @Test
    fun aSecondNewMapLeavesTheFirstAlone() {
        press("save")
        press("save-confirm")
        assertEquals(listOf("Untitled map 2.slothmap", "Untitled map.slothmap"), names())
        assertEquals("another map", File(folder, "Untitled map.slothmap").readText())
        compose.onNodeWithTag("title").assertTextEquals("Untitled map 2")
    }

    @Test
    fun aTakenNameSaysReplace() {
        press("save")
        compose.onNodeWithTag("save-name").performTextReplacement("Untitled map")
        compose.onNodeWithTag("save-confirm").assertTextEquals("Replace")
        press("save-confirm")
        assertTrue(File(folder, "Untitled map.slothmap").readText() != "another map")
    }

    @Test
    fun saveAsAsksAgain() {
        press("save")
        press("save-confirm")
        press("more")
        press("save-as")
        compose.onNodeWithTag("save-name").performTextReplacement("Crypt")
        press("save-confirm")
        assertTrue("Crypt.slothmap" in names())
        compose.onNodeWithTag("title").assertTextEquals("Crypt")
    }

    @Test
    fun aNameNoFileCanHaveIsRefused() {
        press("save")
        compose.onNodeWithTag("save-name").performTextReplacement("a/b")
        compose.onNodeWithTag("save-confirm").assertIsNotEnabled()
        for (bad in listOf("", "  ", ".hidden", "x:y", "a".repeat(260))) {
            assertNull(bad, mapFile(folder, bad, "slothmap"))
        }
        assertEquals("Crypt.slothmap", mapFile(folder, " Crypt.slothmap ", "slothmap")?.name)
    }
}
