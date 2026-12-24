package app.mapsloth

import android.content.Context
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.test.core.app.ApplicationProvider
import app.mapsloth.ui.App
import app.mapsloth.ui.MapSlothTheme
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.io.File

/** The version and the licences, from the start screen (ADR-0057). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w1280dp-h800dp-land-mdpi")
class AboutTest {
    @get:Rule val compose = createComposeRule()

    @get:Rule val tmp = TemporaryFolder()

    @Test
    fun aboutShowsTheWorkspacesVersionAndTheLicences() {
        val files = ApplicationProvider.getApplicationContext<Context>().filesDir
        val core = testCore(files, tmp.newFolder("maps"))
        compose.setContent { MapSlothTheme { App(core) } }
        compose.onNodeWithTag("about").performClick()
        val version = File("../../Cargo.toml").readLines()
            .first { it.startsWith("version = ") }.substringAfter('"').substringBefore('"')
        compose.onNodeWithText("MapSloth Test $version-test", substring = true).assertIsDisplayed()
        compose.onNodeWithTag("licenses").assertIsDisplayed()
        compose.onNodeWithTag("close-about").performClick()
        compose.onNodeWithTag("licenses").assertDoesNotExist()
    }
}
