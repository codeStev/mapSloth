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
