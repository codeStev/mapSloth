// Code that breaks every ADL rule of the Android app (ADR-0104), like
// xtask/fixtures/violating for the Rust rules. Never part of the app: the
// ArchUnit tests read its classes from their folder.
plugins {
    alias(libs.plugins.kotlin.jvm)
}

kotlin { jvmToolchain(17) }
