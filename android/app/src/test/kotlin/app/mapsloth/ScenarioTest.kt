package app.mapsloth

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.test.core.app.ApplicationProvider
import java.io.File
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.annotation.Config

/** One step of a scenario (the format: `scenarios/README.md`, ADR-0108). */
sealed interface Step {
    data class Press(val id: String) : Step
    data class Answer(val reply: String) : Step
    data class Expect(val id: String, val startsWith: Boolean, val text: String) : Step
}

/** Reads a scenario; the Rust parser checks the ids against the registry. */
fun parseScenario(text: String): List<Step> =
    text.lines().map(String::trim).filter { it.isNotEmpty() && !it.startsWith("#") }.map { line ->
        val verb = line.substringBefore(' ')
        val rest = line.substringAfter(' ', "").trim()
        when (verb) {
            "press" -> Step.Press(rest)
            "answer" -> Step.Answer(rest)
            "expect" -> {
                val id = rest.substringBefore(' ')
                var expected = rest.substringAfter(' ').trim()
                val starts = expected.startsWith("starts ")
                if (starts) expected = expected.removePrefix("starts ").trim()
                Step.Expect(id, starts, expected.removeSurrounding("\""))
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
@Config(sdk = [36])
class ScenarioTest(private val name: String) {
    @get:Rule val compose = createComposeRule()
    @get:Rule val tmp = TemporaryFolder()

    companion object {
        private val dir = File(System.getProperty("mapsloth.scenarios") ?: "../../scenarios")

        @JvmStatic
        @ParameterizedRobolectricTestRunner.Parameters(name = "{0}")
        fun scenarios(): List<Array<Any>> =
            dir.listFiles { f -> f.name.endsWith(".scenario") }!!
                .map { it.name.removeSuffix(".scenario") }
                .sorted()
                .map { arrayOf<Any>(it) }
    }

    /** What the element tagged [id] shows. */
    private fun text(id: String): String {
        val config = compose.onNodeWithTag(id, useUnmergedTree = true).fetchSemanticsNode().config
        return config.getOrNull(SemanticsProperties.Text)?.joinToString("") { it.text } ?: ""
    }

    @Test
    fun runs() {
        val core = Core(ApplicationProvider.getApplicationContext(), tmp.newFolder("maps"))
        compose.setContent { MapSlothTheme { App(core) } }
        for (step in parseScenario(File(dir, "$name.scenario").readText())) {
            when (step) {
                is Step.Press -> compose.onNodeWithTag(step.id).performClick()
                // Android saves into its folder under the suggested name
                // without asking (Core), so `answer save` needs no reply.
                is Step.Answer -> check(step.reply == "save") { "can't answer `${step.reply}`" }
                is Step.Expect -> {
                    val shown = text(step.id)
                    val fits = if (step.startsWith) shown.startsWith(step.text) else shown == step.text
                    assertTrue("$name: ${step.id} shows \"$shown\", expected \"${step.text}\"", fits)
                }
            }
            compose.waitForIdle()
        }
        assertTrue("$name: nobody answers ${core.questions.toList()}", core.questions.isEmpty())
    }
}
