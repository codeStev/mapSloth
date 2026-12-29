package app.mapsloth

import android.app.Application
import android.content.Context
import android.content.Intent.ACTION_OPEN_DOCUMENT
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.test.core.app.ApplicationProvider
import app.mapsloth.bridge.Core
import app.mapsloth.ui.App
import app.mapsloth.ui.MapSlothTheme
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/** Packs chosen with Android's file picker, also on a device without one. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w1280dp-h800dp-land-mdpi")
class FilePickerTest {
    @get:Rule val compose = createComposeRule()

    @get:Rule val tmp = TemporaryFolder()

    private val app = shadowOf(ApplicationProvider.getApplicationContext<Application>())
    private lateinit var core: Core

    @Before
    fun open() {
        core = testCore(ApplicationProvider.getApplicationContext<Context>().filesDir, tmp.newFolder("maps"))
        compose.setContent { MapSlothTheme { App(core) } }
        listOf("new-map", "create-map", "library").forEach(::press)
    }

    private fun press(tag: String) {
        compose.onNodeWithTag(tag).performClick()
        compose.waitForIdle()
    }

    @Test
    fun choosingPacksOpensAndroidsFilePicker() {
        press("library-import")
        press("choose-packs")
        assertEquals(ACTION_OPEN_DOCUMENT, app.nextStartedActivity.action)
        compose.onNodeWithTag("no-file-picker").assertDoesNotExist()
    }

    @Test
    fun withoutAFilePickerItNamesTheOtherWay() {
        // As a device does that has no app for it.
        app.checkActivities(true)
        press("library-import")
        press("choose-packs")
        compose.onNodeWithTag("no-file-picker").assertTextContains("Import packs", substring = true)
    }
}
