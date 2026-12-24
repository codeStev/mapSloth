// MapSloth for Android tablets (ADR-0097, ADR-0102): a Compose UI over
// the shared Rust core in ../crates.
//
// Google's mirror of Maven Central comes before Maven Central itself, which
// refuses CI runners that download a lot (429 Too Many Requests).
pluginManagement {
    repositories {
        google()
        maven("https://maven-central.storage-download.googleapis.com/maven2")
        gradlePluginPortal()
        mavenCentral()
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        maven("https://maven-central.storage-download.googleapis.com/maven2")
        mavenCentral()
    }
}

rootProject.name = "MapSloth"
include(":app")
// Violates every architecture rule, to prove the rules fire (ADR-0104).
include(":arch-fixtures")
