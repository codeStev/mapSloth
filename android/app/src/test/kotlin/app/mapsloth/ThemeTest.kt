package app.mapsloth

import android.content.Context
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.test.core.app.ApplicationProvider
import app.mapsloth.ui.App
import app.mapsloth.ui.Canvas
import app.mapsloth.ui.MOSS_DARK
import app.mapsloth.ui.MapSlothTheme
import app.mapsloth.ui.themeOf
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.io.File

/** The suite's themes on Compose (ADR-0112). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w1280dp-h800dp-land-mdpi")
class ThemeTest {
    @get:Rule val compose = createComposeRule()

    @get:Rule val tmp = TemporaryFolder()

    /** Text without a colour of its own is readable on the dark ground. */
    @Test
    fun plainTextTakesTheThemesInk() {
        var ink = Color.Unspecified
        var expected = Color.Black
        compose.setContent {
            MapSlothTheme {
                ink = LocalContentColor.current
                expected = MaterialTheme.colorScheme.onSurface
            }
        }
        compose.waitForIdle()
        assertEquals(expected, ink)
    }

    @Test
    fun aThemeChosenInTheViewMenuColoursTheApp() {
        val files = ApplicationProvider.getApplicationContext<Context>().filesDir
        val folder = tmp.newFolder("maps")
        File(folder, "Themes").mkdir()
        File(folder, "Themes/mine.json").writeText(
            """{"name": "Mine", "base": "dark", "color": {"tokens": [{"name": "panel", "value": "#102030"}]}}""",
        )
        File(folder, "Themes/broken.json").writeText("{")
        val core = testCore(files, folder)
        var panel = Color.Unspecified
        compose.setContent {
            MapSlothTheme(themeOf(core)) {
                panel = MaterialTheme.colorScheme.surface
                App(core)
            }
        }
        for (tag in listOf("new-map", "create-map", "view")) compose.onNodeWithTag(tag).performClick()
        assertEquals("the default", MOSS_DARK, core.look.colors(dark = true))
        compose.onNodeWithTag("theme-problem").performScrollTo().assertTextContains("broken", substring = true)
        for ((id, color) in listOf("parchment-light" to 0xFFEFE2C4, "mine" to 0xFF102030)) {
            compose.onNodeWithTag("theme:$id").performScrollTo().performClick()
            compose.waitForIdle()
            assertEquals(id, Color(color), panel)
        }
    }

    /** The map's overlay colours are the design's (no theme changes them). */
    @Test
    fun canvasColoursAreTheTokens() {
        val tokens = JSONObject(File("../../crates/sloth-ui/tokens.json").readText())
            .getJSONObject("color").getJSONArray("tokens")
        val values = (0 until tokens.length()).map(tokens::getJSONObject).associate {
            it.getString("name") to it.get("value").toString()
        }
        val shown = mapOf(
            "select" to Canvas.select, "draft" to Canvas.draft, "draft-dot" to Canvas.draftDot,
            "warning" to Canvas.warning, "notice" to Canvas.notice, "brush" to Canvas.brush,
            "brush-edge" to Canvas.brushEdge, "card" to Canvas.card, "ink" to Canvas.ink,
            "on-select" to Canvas.onSelect, "casing" to Canvas.casing, "portal" to Canvas.portal,
            "link-label" to Canvas.linkLabel,
        )
        for ((name, color) in shown) {
            val argb = "%08x".format(color.toArgb())
            val token = values.getValue("canvas-$name").removePrefix("#").padEnd(8, 'f')
            assertEquals(name, token, argb.drop(2) + argb.take(2))
        }
    }
}
