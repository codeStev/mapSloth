// MapSloth for Android tablets (ADR-0097, ADR-0102): a Compose UI over
// the shared Rust core in ../crates.
pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
    }
}

rootProject.name = "MapSloth"
include(":app")
// Violates every architecture rule, to prove the rules fire (ADR-0104).
include(":arch-fixtures")
