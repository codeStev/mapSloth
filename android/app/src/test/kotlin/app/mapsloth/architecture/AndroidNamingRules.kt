// ADL: docs/architecture/android-naming.adl sha256=af4619dde212db1391a77a13aad3251b4f8b18303953f9a866647dd830eb57cb
package app.mapsloth.architecture

import com.tngtech.archunit.core.domain.JavaClass
import com.tngtech.archunit.lang.ArchCondition
import com.tngtech.archunit.lang.ConditionEvents
import com.tngtech.archunit.lang.SimpleConditionEvent
import com.tngtech.archunit.lang.syntax.ArchRuleDefinition.classes
import com.tngtech.archunit.lang.syntax.ArchRuleDefinition.methods
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.Parameterized

/** Fails for an implementor of a bridge interface not named after it. */
private val namedAfterItsPort = object : ArchCondition<JavaClass>(
    "be named after the bridge interface they implement"
) {
    override fun check(item: JavaClass, events: ConditionEvents) {
        item.allRawInterfaces
            .filter { it.packageName.startsWith("app.mapsloth.bridge") }
            .forEach { port ->
                val fits = item.simpleName.endsWith(port.simpleName)
                events.add(SimpleConditionEvent(item, fits, "${item.name} implements ${port.simpleName}"))
            }
    }
}

/** Names in the Android app (ADR-0104, ADR-0110). */
@RunWith(Parameterized::class)
class AndroidNamingRules(private val rule: AdlRule) {
    @Test fun appHolds() = rule.holds()

    @Test fun fixtureViolates() = rule.fires()

    companion object {
        @JvmStatic
        @Parameterized.Parameters(name = "{0}")
        fun rules() = listOf(
            AdlRule(
                "ASSERT(PUBLIC COMPOSABLES in Screens are named *Screen)",
                methods().that().areDeclaredInClassesThat().resideInAPackage("app.mapsloth.ui.screen..")
                    // Top-level functions, not lambdas inlined from libraries.
                    .and().arePublic().and().areStatic()
                    .and().areAnnotatedWith("androidx.compose.runtime.Composable")
                    .should().haveNameEndingWith("Screen"),
            ),
            AdlRule(
                "ASSERT(CLASSES in Platform that implement an INTERFACE of Bridge are named *INTERFACE)",
                classes().that().resideInAPackage("app.mapsloth.platform..").should(namedAfterItsPort),
            ),
        )
    }
}
