package app.mapsloth

import android.content.Context
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipe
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
import uniffi.mapsloth_session.Answer
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.Point
import java.io.File

/** Portals: drawn, shown on the map, linked and followed. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w1280dp-h800dp-land-mdpi")
class PortalsTest {
    @get:Rule val compose = createComposeRule()

    @get:Rule val tmp = TemporaryFolder()

    private lateinit var core: Core

    @Before
    fun open() {
        val files = ApplicationProvider.getApplicationContext<Context>().filesDir
        core = testCore(files, tmp.newFolder("maps"))
        compose.setContent { MapSlothTheme { App(core) } }
        press("new-map")
        press("create-map")
    }

    private fun press(tag: String) {
        compose.onNodeWithTag(tag).performClick()
        compose.waitForIdle()
    }

    /** Drags an area two cells wide from ([x], [y]). */
    private fun drag(x: Double, y: Double) {
        val from = core.screenPoint(x, y)
        val to = core.screenPoint(x + 2, y + 2)
        val px = compose.density.density
        compose.onNodeWithTag("map").performTouchInput {
            swipe(
                Offset(from.x.toFloat() * px, from.y.toFloat() * px),
                Offset(to.x.toFloat() * px, to.y.toFloat() * px)
            )
        }
        compose.waitForIdle()
    }

    private fun portalTool() {
        compose.onNodeWithTag("tool:mapsloth.portal").performScrollTo().performClick()
        compose.waitForIdle()
    }

    private fun save(name: String) {
        core.send(Intent.SaveMap)
        core.answer(Answer.Path(File(core.folder, "$name.slothmap").path))
        compose.waitForIdle()
    }

    @Test
    fun aPortalOnTheMapShowsItsLink() {
        portalTool()
        drag(14.0, 4.0)
        drag(18.0, 8.0)
        val view = core.portals!!
        assertEquals(2, view.markers.size)
        assertEquals(1, view.links.size)
        // The marks are on the screen, where the map shows them.
        assertEquals(core.screenPoint(14.0, 4.0).x, view.markers[0].rect.min.x, 0.01)
        assertEquals("Leads to the other area on this map", view.target)
        compose.onNodeWithTag("portal-target").assertExists()
        core.show(core.switches.copy(editorMarks = false))
        assertEquals("shown while the tool works on them", 2, core.portals!!.markers.size)
        compose.onNodeWithTag("tool:mapsloth.wall").performScrollTo().performClick()
        compose.waitForIdle()
        assertTrue(core.portals!!.markers.isEmpty())
    }

    @Test
    fun aPortalIsLinkedToAnotherMapAndFollowed() {
        portalTool()
        drag(14.0, 4.0)
        press("done")
        save("Cellar")
        core.send(Intent.NewMap(Point(30.0, 20.0)))
        portalTool()
        drag(14.0, 4.0)
        press("done")
        save("Hall")
        compose.onNodeWithTag("portal-choose-map").performScrollTo().performClick()
        compose.waitUntil(5_000) { core.questions.isNotEmpty() }
        compose.waitForIdle()
        core.answer(Answer.Path(File(core.folder, "Cellar.slothmap").path))
        compose.waitForIdle()
        compose.onNodeWithTag("portal-link").performScrollTo().performClick()
        compose.waitForIdle()
        assertTrue(core.portals!!.target.contains("Cellar.slothmap"))
        core.send(Intent.SaveMap)
        compose.onNodeWithTag("portal-follow").performScrollTo().performClick()
        compose.waitForIdle()
        assertEquals("Cellar", core.title)
        assertTrue(core.portals!!.selected)
    }
}
