import com.github.jk1.license.filter.DependencyFilter
import com.github.jk1.license.filter.LicenseBundleNormalizer
import com.github.jk1.license.render.ReportRenderer
import com.github.jk1.license.render.TextReportRenderer
import org.gradle.api.tasks.Exec

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
    alias(libs.plugins.license.report)
}

/** The Cargo workspace with the Rust core. */
val workspace: File = rootDir.parentFile

/** Where cargo-ndk puts the Rust library, by ABI. */
val rustLibs = layout.buildDirectory.dir("rust/jniLibs")

/** The Kotlin bindings UniFFI generates from it (never edited, ADR-0101). */
val bindings = layout.buildDirectory.dir("generated/uniffi")

/** Rust in release mode unless `-Prust.debug` (debug Rust is slow to draw). */
val rustRelease = !project.hasProperty("rust.debug")
val rustProfile = if (rustRelease) "release" else "debug"

/** The workspace's version, the desktop app's too. */
val appVersion: String = workspace.resolve("Cargo.toml").readLines()
    .first { it.startsWith("version = ") }.substringAfter('"').substringBefore('"')

/** Android only updates to a higher number: 0.2.0 is 200, 1.0.0 is 10000. */
val appVersionCode = appVersion.split(".").fold(0) { code, part -> code * 100 + part.toInt() }

/** The licence notices `packaging/android-licenses.sh` writes; About shows them. */
val notices = layout.buildDirectory.dir("notices")

/** The release's signing key (ADR-0102): a path and its password, both only in the environment. */
val keystore: String? = System.getenv("MAPSLOTH_KEYSTORE")

android {
    namespace = "app.mapsloth"
    compileSdk {
        version = release(37) { minorApiLevel = 1 }
    }

    defaultConfig {
        applicationId = "app.mapsloth"
        minSdk = 30
        targetSdk = 36
        versionCode = appVersionCode
        versionName = appVersion
        ndk { abiFilters += "arm64-v8a" }
    }

    // Test builds are an app of their own beside the released one, "MapSloth
    // Test" (its name and icon are in src/debug, ADR-0114).
    buildTypes.getByName("debug") {
        applicationIdSuffix = ".debug"
        // The commit CI builds, by which the app knows its own build (ADR-0115).
        val commit = System.getenv("MAPSLOTH_COMMIT")?.take(7)?.let { "+$it" }.orEmpty()
        versionNameSuffix = "-test$commit"
    }

    if (keystore != null) {
        signingConfigs.create("release") {
            storeFile = file(keystore)
            storePassword = System.getenv("MAPSLOTH_KEYSTORE_PASSWORD")
            keyAlias = "mapsloth"
            keyPassword = storePassword
        }
        buildTypes.getByName("release") { signingConfig = signingConfigs.getByName("release") }
    }

    buildFeatures { compose = true }

    sourceSets {
        getByName("main") {
            jniLibs.directories.add(rustLibs.get().asFile.path)
            kotlin.directories.add(bindings.get().asFile.path)
            assets.directories.add(notices.get().asFile.path)
        }
    }

    testOptions {
        unitTests.isIncludeAndroidResources = true
    }

    // The same key for every debug build, from CI or any computer, so each
    // installs over the others. Public on purpose; releases have their own.
    signingConfigs.getByName("debug") {
        storeFile = rootProject.file("debug.keystore")
        storePassword = "android"
        keyAlias = "androiddebugkey"
        keyPassword = "android"
    }

    lint {
        // Clean code (ADR-0104): warnings fail, as Clippy's do.
        warningsAsErrors = true
        checkDependencies = false
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

kotlin {
    jvmToolchain(17)
    compilerOptions { allWarningsAsErrors = true }
}

/** Builds the Rust library for the device with cargo-ndk (ADR-0102). */
val cargoBuild = tasks.register<Exec>("cargoBuild") {
    group = "rust"
    description = "Builds libmapsloth_android.so for arm64-v8a."
    workingDir = workspace
    val args = mutableListOf(
        "cargo", "ndk", "-t", "arm64-v8a", "-P", "30",
        "-o", rustLibs.get().asFile.path,
        "build", "-p", "mapsloth-android",
    )
    if (rustRelease) args += "--release"
    commandLine(args)
    outputs.dir(rustLibs)
    outputs.upToDateWhen { false } // cargo knows what changed
}

/** Generates the Kotlin bindings from the built library (ADR-0101). */
val uniffiBindgen = tasks.register<Exec>("uniffiBindgen") {
    group = "rust"
    description = "Generates the UniFFI Kotlin bindings."
    dependsOn(cargoBuild)
    workingDir = workspace
    val library = workspace.resolve("target/aarch64-linux-android/$rustProfile/libmapsloth_android.so")
    commandLine(
        "cargo", "run", "-q", "-p", "mapsloth-android", "--features", "bindgen",
        "--bin", "uniffi-bindgen", "--", "generate",
        "--library", library.path,
        "--language", "kotlin", "--no-format",
        "--out-dir", bindings.get().asFile.path,
    )
    outputs.dir(bindings)
    outputs.upToDateWhen { false }
}

tasks.named("preBuild") { dependsOn(uniffiBindgen) }

/** No release without the licence notices (ADR-0057). */
val checkNotices = tasks.register("checkNotices") {
    val file = notices.get().file("licenses.txt").asFile
    doLast { check(file.exists()) { "Run packaging/android-licenses.sh first: $file is missing" } }
}

tasks.matching { it.name == "assembleRelease" }.configureEach { dependsOn(checkNotices) }

/**
 * The Rust library for this computer, for the JVM tests (Robolectric):
 * the generated bindings load it through JNA from `target/debug`.
 */
val cargoHostBuild = tasks.register<Exec>("cargoHostBuild") {
    group = "rust"
    description = "Builds libmapsloth_android for the host, for the JVM tests."
    workingDir = workspace
    commandLine("cargo", "build", "-q", "-p", "mapsloth-android")
    outputs.upToDateWhen { false }
}

tasks.withType<Test>().configureEach {
    // Robolectric's Android 16 (SDK 36) needs Java 21 or newer.
    javaLauncher = javaToolchains.launcherFor { languageVersion = JavaLanguageVersion.of(25) }
    dependsOn(cargoHostBuild)
    // Robolectric fetches its Android itself: from the mirror too (settings.gradle.kts).
    systemProperty("robolectric.dependency.repo.id", "maven-central-mirror")
    systemProperty(
        "robolectric.dependency.repo.url",
        "https://maven-central.storage-download.googleapis.com/maven2",
    )
    systemProperty("jna.library.path", workspace.resolve("target/debug").path)
    systemProperty("mapsloth.scenarios", workspace.resolve("scenarios").path)
    // The ArchUnit rules must fire on the violating fixture (ADR-0104).
    val fixtures = project(":arch-fixtures").layout.buildDirectory.dir("classes/kotlin/main")
    dependsOn(":arch-fixtures:classes")
    systemProperty("mapsloth.arch-fixtures", fixtures.get().asFile.path)
    inputs.dir(fixtures)
    // Re-run when a scenario or the Rust library changes.
    inputs.dir(workspace.resolve("scenarios"))
    inputs.file(workspace.resolve("target/debug/libmapsloth_android.so"))
}

dependencies {
    val bom = platform(libs.compose.bom)
    implementation(bom)
    implementation(libs.compose.ui)
    implementation(libs.compose.material3)
    implementation(libs.compose.ui.tooling.preview)
    implementation(libs.activity.compose)
    implementation(libs.core.ktx)
    implementation(libs.smbj)
    implementation("${libs.jna.get()}@aar")
    debugImplementation(libs.compose.ui.tooling)

    testImplementation(bom)
    testImplementation(libs.compose.ui.test.junit4)
    testImplementation(libs.robolectric)
    testImplementation(libs.junit)
    testImplementation(libs.archunit)
    // JNA for the JVM (the AAR's native part is Android's).
    testImplementation(libs.jna)
    debugImplementation(libs.compose.ui.test.manifest)
}

/**
 * Clean code (ADR-0104): detekt with its ktlint rules over the app, its
 * tests and the build files, any finding fails. Run by its command line:
 * the 1.x Gradle plugin predates this Android Gradle plugin.
 */
val detektClasspath = configurations.create("detekt")

dependencies {
    detektClasspath(libs.detekt.cli)
    detektClasspath(libs.detekt.formatting)
}

val detekt = tasks.register<JavaExec>("detekt") {
    group = "verification"
    description = "Checks the Kotlin code with detekt and its ktlint rules."
    val config = rootProject.file("detekt.yml")
    val sources =
        files("src", "build.gradle.kts", rootProject.file("build.gradle.kts"), rootProject.file("settings.gradle.kts"))
    inputs.files(config, sources.asFileTree)
    classpath = detektClasspath
    mainClass = "io.gitlab.arturbosch.detekt.cli.Main"
    args(
        "--input",
        sources.joinToString(","),
        "--config",
        config.path,
        "--build-upon-default-config",
        "--jvm-target",
        "17",
    )
    if (project.hasProperty("detekt.fix")) args("--auto-correct")
}

tasks.named("check") { dependsOn(detekt, "checkLicense") }

/**
 * UI parity, the compile-time half (ADR-0099): compiles the unit-test
 * source set, whose `Parity.kt` names every intent and event without
 * `else`. A new one in the session fails here until it's listed.
 */
tasks.register("parityCheck") {
    group = "verification"
    description = "Compiles the exhaustive parity whens over the session's intents and events."
    dependsOn("compileDebugUnitTestKotlin")
}

/**
 * The Gradle dependencies' licences (ADR-0057, ADR-0102): `checkLicense`
 * fails on one not in `allowed-licenses.json` (permissive only, like
 * deny.toml); `generateLicenseReport` writes their notices for the app's
 * third-party licences. Only what the APK contains.
 */
licenseReport {
    configurations = arrayOf("releaseRuntimeClasspath")
    filters = arrayOf<DependencyFilter>(LicenseBundleNormalizer())
    allowedLicensesFile = rootProject.file("allowed-licenses.json")
    renderers = arrayOf<ReportRenderer>(TextReportRenderer("THIRD-PARTY-NOTICES.txt"))
}
