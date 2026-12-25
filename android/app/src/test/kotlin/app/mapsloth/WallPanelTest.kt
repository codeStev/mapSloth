package app.mapsloth

import android.content.Context
import android.os.Looper
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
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
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.Point
import uniffi.mapsloth_session.Widget

/** The Wall tool's shadow menu (ADR-0133). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w1280dp-h800dp-land-mdpi")
class WallPanelTest {
    @get:Rule val compose = createComposeRule()

    @get:Rule val tmp = TemporaryFolder()

    private lateinit var core: Core

    @Before
    fun open() {
        core = testCore(ApplicationProvider.getApplicationContext<Context>().filesDir, tmp.newFolder("maps"))
        core.send(Intent.NewMap(Point(30.0, 20.0)))
        compose.setContent { MapSlothTheme { MapScreen(core, onBack = {}) } }
        settle()
    }

    private fun settle() {
        shadowOf(Looper.getMainLooper()).idle()
        compose.waitForIdle()
    }

    private fun shadow(): Int = core.panel!!.panel.widgets
        .filterIsInstance<Widget.Menu>()
        .single { it.id == "shadow" }
        .selected
        .toInt()

    @Test
    fun newWallsGetAShadow() {
        compose.onNodeWithTag("tool:mapsloth.wall").performScrollTo().performClick()
        settle()
        assertEquals(0, shadow())
        compose.onNodeWithTag("panel:shadow").performScrollTo().performClick()
        settle()
        compose.onNodeWithText("Soft shadow").performClick()
        settle()
        assertEquals(1, shadow())
    }

    @Test
    @Config(sdk = [36], qualifiers = "w780dp-h318dp-land-mdpi")
    fun newWallsGetAShadowOnAPhone() = newWallsGetAShadow()
}
