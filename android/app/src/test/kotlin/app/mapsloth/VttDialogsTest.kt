package app.mapsloth

import android.content.Context
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.v2.createComposeRule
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
import org.robolectric.annotation.Config

/** *VTT connections* and *Send to Foundry VTT*, without a relay to answer. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w1280dp-h800dp-land-mdpi")
class VttDialogsTest {
    @get:Rule val compose = createComposeRule()

    @get:Rule val tmp = TemporaryFolder()

    private lateinit var core: Core

    @Before
    fun open() {
        core = testCore(ApplicationProvider.getApplicationContext<Context>().filesDir, tmp.newFolder("maps"))
        compose.setContent { MapSlothTheme { App(core) } }
        press("new-map")
        press("create-map")
    }

    private fun press(tag: String) {
        compose.onNodeWithTag(tag).performClick()
        compose.waitForIdle()
    }

    @Test
    fun aConnectionIsAddedAndItsKeyKept() {
        press("more")
        press("connections")
        press("conn-add")
        compose.onNodeWithTag("conn-name").performTextReplacement("Home")
        compose.onNodeWithTag("conn-url").performTextReplacement("http://localhost:1")
        compose.onNodeWithTag("conn-key").performTextReplacement("geheim")
        press("conn-close")
        assertEquals(listOf("File", "Home"), core.vtt.view!!.targets)
        assertEquals("Encrypted on this device", core.vtt.connections!!.kept)
        assertEquals("", core.vtt.connection.key)
        press("more")
        press("connections")
        press("conn-forget")
        assertEquals("", core.vtt.connections!!.kept)
    }

    @Test
    fun sendingWithoutAConnectionAsksForOne() {
        press("more")
        press("send")
        compose.onNodeWithTag("conn-add").assertExists()
        press("conn-add")
        press("conn-close")
        press("more")
        press("send")
        compose.onNodeWithTag("send-name").assertExists()
        compose.onNodeWithTag("send-confirm").assertIsNotEnabled()
        assertTrue(core.vtt.form.sceneName.isNotEmpty())
        // What sending takes along, as the export dialog says it.
        assertTrue(core.vtt.summary()!!.lines.isNotEmpty())
    }
}
