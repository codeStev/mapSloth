package app.mapsloth.architecture

import com.tngtech.archunit.core.domain.JavaClasses
import com.tngtech.archunit.core.importer.ClassFileImporter
import com.tngtech.archunit.lang.ArchRule
import org.junit.Assert.assertTrue
import java.io.File

/** One `ASSERT` of an ADL file, quoted, and the rule that checks it (ADR-0104). */
class AdlRule(val assert: String, private val rule: ArchRule) {
    override fun toString() = assert

    /** The app keeps to the rule. */
    fun holds() = rule.check(APP)

    /** The violating fixture breaks it: the rule can fire at all. */
    fun fires() = assertTrue(
        "nothing in android/arch-fixtures breaks $assert",
        rule.evaluate(FIXTURE).hasViolation(),
    )

    private companion object {
        /** The app's own classes, without its tests. */
        val APP: JavaClasses = ClassFileImporter()
            .withImportOption { !it.contains("UnitTest") }
            .importPackages("app.mapsloth")

        /** Read from its folder: its packages are the app's. */
        val FIXTURE: JavaClasses = ClassFileImporter()
            .importPath(File(checkNotNull(System.getProperty("mapsloth.arch-fixtures"))).toPath())
    }
}
