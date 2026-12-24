// ADL: docs/architecture/android.adl sha256=d68350e5df4189602fe115d685267b234c0d467fc06c1b61924970b1167472e4
package app.mapsloth.architecture

import com.tngtech.archunit.base.DescribedPredicate
import com.tngtech.archunit.core.domain.JavaClass
import com.tngtech.archunit.core.domain.JavaClass.Predicates.resideInAnyPackage
import com.tngtech.archunit.lang.ArchRule
import com.tngtech.archunit.lang.syntax.ArchRuleDefinition.classes
import com.tngtech.archunit.lang.syntax.ArchRuleDefinition.noClasses
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.Parameterized

private const val UI = "app.mapsloth.ui.."
private const val BRIDGE = "app.mapsloth.bridge.."
private const val PLATFORM = "app.mapsloth.platform.."
private const val APP = "app.mapsloth.app.."

/** The objects that call into Rust, with what is nested in them. */
private val LIVE_SESSION = listOf("MapSloth", "Listener", "Dirs").map { "uniffi.mapsloth_android.$it" }

private val liveSession = DescribedPredicate.describe<JavaClass>("the live session") { c ->
    LIVE_SESSION.any { c.name == it || c.name.startsWith("$it$") }
}

private fun independent(of: String, vararg packages: String, session: Boolean = true): ArchRule {
    val targets = resideInAnyPackage(*packages).let { if (session) it.or(liveSession) else it }
    return noClasses().that().resideInAPackage(of).should().dependOnClassesThat(targets)
}

/** The Android app's packages (ADR-0104, ADR-0110). */
@RunWith(Parameterized::class)
class AndroidRules(private val rule: AdlRule) {
    @Test fun appHolds() = rule.holds()

    @Test fun fixtureViolates() = rule.fires()

    companion object {
        @JvmStatic
        @Parameterized.Parameters(name = "{0}")
        fun rules() = listOf(
            AdlRule(
                "ASSERT(MapSlothAndroid contains only {Ui, Bridge, Platform, App})",
                // `R` is generated into the app's namespace.
                classes().that().resideInAPackage("app.mapsloth..")
                    .and().haveNameNotMatching("""app\.mapsloth\.R(\$.*)?""")
                    .should().resideInAnyPackage(UI, BRIDGE, PLATFORM, APP),
            ),
            AdlRule(
                "ASSERT(Ui has NO DEPENDENCY on {Platform, App, LiveSession})",
                independent(UI, PLATFORM, APP),
            ),
            AdlRule(
                "ASSERT(Bridge has NO DEPENDENCY on {Ui, Platform, App})",
                independent(BRIDGE, UI, PLATFORM, APP, session = false),
            ),
            AdlRule(
                "ASSERT(Platform has NO DEPENDENCY on {Ui, App, LiveSession})",
                independent(PLATFORM, UI, APP),
            ),
            AdlRule(
                "ASSERT(App has NO DEPENDENCY on {LiveSession})",
                independent(APP),
            ),
        )
    }
}
