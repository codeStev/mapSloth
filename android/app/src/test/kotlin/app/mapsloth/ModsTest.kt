package app.mapsloth

import android.content.Context
import android.os.Looper
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.test.core.app.ApplicationProvider
import app.mapsloth.bridge.Core
import app.mapsloth.ui.MapSlothTheme
import app.mapsloth.ui.Questions
import app.mapsloth.ui.screen.MapScreen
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
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.Point
import java.io.File

/** The mod manager (ADR-0134) on a tablet and on a phone, with the real example mods. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w1280dp-h800dp-land-mdpi")
class ModsTest {
    @get:Rule val compose = createComposeRule()

    @get:Rule val tmp = TemporaryFolder()

    private lateinit var core: Core

    private lateinit var shared: File

    @Before
    fun openTheManager() {
        shared = tmp.newFolder("maps")
        for (mod in listOf("dungeon-rooms", "round-room")) {
            val built = File(System.getProperty("mapsloth.scenarios")!!, "../mods/built/$mod.slothmod")
            built.copyTo(File(shared, "$mod.slothmod"))
        }
        core = testCore(ApplicationProvider.getApplicationContext<Context>().filesDir, shared)
        core.send(Intent.NewMap(Point(30.0, 20.0)))
        compose.setContent {
            MapSlothTheme {
                MapScreen(core, onBack = {})
                Questions(core)
            }
        }
        fromTheMenu("mods")
    }

    private fun fromTheMenu(entry: String) {
        press("more")
        scrollAndPress(entry)
    }

    private fun scrollAndPress(tag: String) {
        compose.onNodeWithTag(tag).performScrollTo()
        press(tag)
    }

    private fun press(tag: String) {
        compose.onNodeWithTag(tag).performClick()
        compose.waitForIdle()
    }

    private fun waitFor(done: () -> Boolean) = compose.waitUntil(20_000) {
        shadowOf(Looper.getMainLooper()).idle()
        done()
    }

    /** Ticks [mods] in the shared folder; the questions about them come next. */
    private fun pick(vararg mods: String) {
        press("install-mods")
        press("install-mod")
        waitFor { compose.onAllNodesWithTag("pick-mods:${mods[0]}").fetchSemanticsNodes().isNotEmpty() }
        mods.forEach { scrollAndPress("pick-mods:$it") }
        press("pick-mods-add")
    }

    private fun allow() {
        compose.onNodeWithTag("install-mod-yes").assertIsDisplayed()
        press("install-mod-yes")
    }

    private fun modsAreInstalledAndUsed() {
        pick("dungeon-rooms", "round-room")
        repeat(2) { allow() }
        waitFor { core.tools.any { it.id == ROUND_ROOM } }
        compose.onNodeWithTag("mod-on:example.round-room").assertIsOn()
        waitFor { core.commands.any { it.id.startsWith("mod:example.dungeon-rooms:") } }
        // Copies: what was picked stays, and isn't offered twice.
        assertEquals(2, File(shared, "Mods").list()!!.size)
        assertEquals(listOf("dungeon-rooms", "round-room"), core.files("slothmod").map { it.nameWithoutExtension })
        press("mods-close")

        // Its command stands in the menu and is one step to undo.
        assertFalse(core.canUndo)
        fromTheMenu(core.commands.first { it.id.startsWith("mod:example.dungeon-rooms:") }.id)
        assertTrue(core.status, core.canUndo)
        core.send(Intent.Undo)
        assertFalse(core.canUndo)

        // Switched off, the tool is gone; removed, the mod is.
        fromTheMenu("mods")
        scrollAndPress("mod-on:example.round-room")
        compose.onNodeWithTag("mod-on:example.round-room").assertIsOff()
        assertTrue(core.tools.none { it.id == ROUND_ROOM })
        scrollAndPress("mod-remove:example.round-room")
        assertEquals("asked first", 2, core.mods.size)
        press("mod-remove-yes")
        assertEquals(listOf("example.dungeon-rooms"), core.mods.map { it.id })
    }

    @Test
    fun modsAreInstalledAndUsedOnATablet() = modsAreInstalledAndUsed()

    @Test
    @Config(qualifiers = PHONE)
    fun modsAreInstalledAndUsedOnAPhone() = modsAreInstalledAndUsed()

    @Test
    @Config(qualifiers = PHONE)
    fun aRefusedModIsNotInstalled() {
        pick("round-room")
        compose.onNodeWithText("Cancel").performClick()
        compose.waitForIdle()
        assertTrue(core.mods.isEmpty() && core.questions.isEmpty())
    }

    private companion object {
        const val PHONE = "w780dp-h318dp-land-mdpi"
        const val ROUND_ROOM = "mod:example.round-room:round-room"
    }
}
