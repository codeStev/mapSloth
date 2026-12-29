package app.mapsloth

import android.content.Context
import android.os.Looper
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ComposeTimeoutException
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
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import java.io.File

/** One step of a scenario (the format: `scenarios/README.md`, ADR-0108). */
sealed interface Step {
    data class Press(val id: String) : Step
    data class Answer(val reply: String) : Step
    data class Tool(val id: String) : Step
    data class Tap(val points: List<Pair<Double, Double>>) : Step
    data class PanelButton(val id: String) : Step
    data class Wheel(val command: String) : Step
    data class Expect(val id: String, val how: String, val text: String) : Step
}

/** Reads a scenario; the Rust parser checks the ids against the registry. */
fun parseScenario(text: String): List<Step> =
    text.lines().map(String::trim).filter { it.isNotEmpty() && !it.startsWith("#") }.map { line ->
        val verb = line.substringBefore(' ')
        val rest = line.substringAfter(' ', "").trim()
        when (verb) {
            "press" -> Step.Press(rest)
            "answer" -> Step.Answer(rest)
            "tool" -> Step.Tool(rest)
            "panel" -> Step.PanelButton(rest)
            "wheel" -> Step.Wheel(rest)
            "tap" -> Step.Tap(
                rest.split(' ').filter(String::isNotEmpty).map {
                    val (x, y) = it.split(',')
                    x.toDouble() to y.toDouble()
                },
            )
            "expect" -> {
                val id = rest.substringBefore(' ')
                var expected = rest.substringAfter(' ').trim()
                var how = "is"
                for (word in listOf("starts", "contains")) {
                    if (expected.startsWith("$word ")) {
                        how = word
                        expected = expected.removePrefix("$word ").trim()
                    }
                }
                Step.Expect(id, how, expected.removeSurrounding("\""))
            }
            else -> error("unknown step `$verb` in `$line`")
        }
    }

/**
 * Android's scenario runner (ADR-0108): every scenario in `scenarios/` on
 * the Compose app over the real Rust session (the host build, loaded
 * through JNA), on Robolectric. Steps address elements by `testTag`.
 */
@RunWith(ParameterizedRobolectricTestRunner::class)
// A landscape tablet, as the app is designed for (ADR-0097).
@Config(sdk = [36], qualifiers = "w1280dp-h800dp-land-mdpi")
class ScenarioTest(private val name: String) {
    @get:Rule val compose = createComposeRule()

    @get:Rule val tmp = TemporaryFolder()

    companion object {
        /** How long background jobs may take, in ms. */
        private const val WAIT = 10_000L

        /** After how long a finger is no longer the hand that holds the pen, in ms. */
        private const val PEN_AWAY = 2_000L

        /** Elements inside the library sheet. */
        private val IN_LIBRARY = setOf("import-packs")

        /** Elements in the levels panel. */
        private val IN_LEVELS = setOf("add-level", "remove-level", "add-layer", "remove-layer")

        /** Elements in the collection panel. */
        private val IN_COLLECTION = setOf("new-collection", "add-to-collection", "save-all")

        /** Elements on Wall check's card. */
        private val IN_WALL_CHECK = setOf("next-wall-issue", "fix-overlaps")

        private val dir = File(System.getProperty("mapsloth.scenarios") ?: "../../scenarios")

        @JvmStatic
        @ParameterizedRobolectricTestRunner.Parameters(name = "{0}")
        fun scenarios(): List<Array<Any>> =
            dir.listFiles { f -> f.name.endsWith(".scenario") }!!
                .map { it.name.removeSuffix(".scenario") }
                .sorted()
                .map { arrayOf<Any>(it) }
    }

    private lateinit var core: Core

    /** What the element tagged [id] shows. */
    private fun text(id: String): String {
        // The activity is there only once something ran.
        val node = compose.onAllNodesWithTag(id, useUnmergedTree = true).fetchSemanticsNodes().firstOrNull()
        val shown = node?.config?.getOrNull(SemanticsProperties.Text)?.joinToString("") { it.text } ?: ""
        // The tool's hint stands on the map, the status line stays free for news.
        return if (id == "status" && shown.isEmpty()) text("hint") else shown
    }

    /** Presses the element [id], opening the sheet or panel it is in. */
    private fun press(id: String) {
        if (id == "tool-wheel") {
            Pen(compose).clickButton()
            // The pen is put away; a touch right after would be the hand's (ADR-0139).
            return compose.mainClock.advanceTimeBy(PEN_AWAY)
        }
        if (id in IN_LIBRARY) {
            compose.onNodeWithTag("library").performClick()
            compose.onNodeWithTag("library-import").performClick()
        }
        if (id == "install-mod") {
            compose.onNodeWithTag("more").performClick()
            compose.onNodeWithTag("mods").performScrollTo().performClick()
            compose.onNodeWithTag("install-mods").performClick()
        }
        if (id in IN_LEVELS) {
            if (compose.onAllNodesWithTag("levels-panel").fetchSemanticsNodes().isEmpty()) {
                compose.onNodeWithTag("levels").performClick()
            }
            compose.onNodeWithTag(id).performScrollTo()
        }
        if (id in IN_COLLECTION) {
            if (compose.onAllNodesWithTag("collection-panel-shown").fetchSemanticsNodes().isEmpty()) {
                compose.onNodeWithTag("more").performClick()
                compose.onNodeWithTag("collection-panel").performClick()
            }
            compose.onNodeWithTag(id).performScrollTo()
        }
        // Wall check's card shows only while it's switched on.
        if (id in IN_WALL_CHECK && !core.switches.wallCheck) core.show(core.switches.copy(wallCheck = true))
        compose.waitForIdle()
        compose.onNodeWithTag(id).performClick()
        // Picked in the shared folder, then allowed (`answer mod`, `answer allow`).
        if (id == "install-mod") installMod()
        // The new map's dialog suggests a size, the export dialog the map's name.
        if (id == "new-map") compose.onNodeWithTag("create-map").performClick()
        if (id == "export") compose.onNodeWithTag("export-confirm").performClick()
    }

    private fun installMod() {
        val picked = "pick-mods:round-room"
        compose.waitUntil(WAIT) { compose.onAllNodesWithTag(picked).fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithTag(picked).performClick()
        compose.onNodeWithTag("pick-mods-add").performClick()
        compose.onNodeWithTag("install-mod-yes").performClick()
        compose.onNodeWithTag("mods-close").performClick()
    }

    /** Taps the open wheel's entry that runs [command] (the map gets the tap). */
    private fun pickFromWheel(command: String) {
        val entry = compose.onNodeWithTag("wheel:$command").fetchSemanticsNode().boundsInRoot
        val map = compose.onNodeWithTag("map").fetchSemanticsNode().boundsInRoot
        compose.onNodeWithTag("map").performTouchInput { click(entry.center - map.topLeft) }
    }

    private fun expect(step: Step.Expect) {
        val fits = { shown: String ->
            when (step.how) {
                "starts" -> shown.startsWith(step.text)
                "contains" -> shown.contains(step.text)
                else -> shown == step.text
            }
        }
        // Background jobs (an import) finish in their time; the session's
        // change signal posts the poll.
        try {
            compose.waitUntil(WAIT) {
                shadowOf(Looper.getMainLooper()).idle()
                fits(text(step.id))
            }
        } catch (_: ComposeTimeoutException) {
            // The assertion below says what it shows instead.
        }
        val shown = text(step.id)
        assertTrue("$name: ${step.id} shows \"$shown\", expected \"${step.text}\"", fits(shown))
    }

    @Test
    fun runs() {
        val folder = tmp.newFolder("maps")
        // The synthetic scenario packs, where Android looks for packs.
        File(dir, "packs").listFiles()?.forEach { it.copyTo(File(folder, it.name)) }
        File(dir, "../mods/built/round-room.slothmod").copyTo(File(folder, "round-room.slothmod"))
        core = testCore(ApplicationProvider.getApplicationContext<Context>().filesDir, folder)
        compose.setContent { MapSlothTheme { App(core) } }
        // `answer save`: the dialog the next step opens takes its suggested name.
        var saves = 0
        for (step in parseScenario(File(dir, "$name.scenario").readText())) {
            when (step) {
                is Step.Press -> {
                    press(step.id)
                    if (step.id == "export") saves--
                }
                is Step.PanelButton -> compose.onNodeWithTag("panel:${step.id}").performScrollTo().performClick()
                is Step.Wheel -> pickFromWheel(step.command)
                is Step.Tool -> {
                    check(core.tools.any { it.id == step.id }) { "no tool `${step.id}`" }
                    compose.onNodeWithTag("tool:${step.id}").performScrollTo().performClick()
                }
                // One finger: taps go to the tool (MapView).
                is Step.Tap -> for ((x, y) in step.points) {
                    val at = core.screenPoint(x, y)
                    val px = compose.density.density
                    compose.onNodeWithTag("map").performTouchInput {
                        click(Offset((at.x * px).toFloat(), (at.y * px).toFloat()))
                    }
                    compose.waitForIdle()
                }
                // Android imports the packs in its folder without asking
                // (Core), so `packs` needs no reply.
                is Step.Answer -> when (step.reply) {
                    "save" -> saves++
                    // Pressing Install does both.
                    "packs", "mod", "allow" -> {}
                    else -> error("can't answer `${step.reply}`")
                }
                is Step.Expect -> expect(step)
            }
            compose.waitForIdle()
            if (saves > 0 && step !is Step.Answer && core.questions.isNotEmpty()) {
                compose.onNodeWithTag("save-confirm").performClick()
                compose.waitForIdle()
                saves--
            }
        }
        assertTrue("$name: $saves answers left over", saves == 0)
        assertTrue("$name: nobody answers ${core.questions.toList()}", core.questions.isEmpty())
    }
}
