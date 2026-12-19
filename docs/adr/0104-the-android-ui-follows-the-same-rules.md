# 0104. The Android UI follows the same rules

- Status: Accepted (by the project owner on 2026-12-19)
- Date: 2026-12-19

## Context
The Android UI is Kotlin and Compose ([0097](0097-android-tablets-with-a-native-compose-ui.md)). The project owner wants it held to the same coding and architecture guidelines as the Rust code:
- clean code;
- hexagonal boundaries ([0002](0002-hexagonal-architecture.md));
- every architecturally relevant decision an ADR ([0001](0001-record-architecture-decisions.md));
- architecture rules written in ADL, each `ASSERT` checked by one named rule ([0011](0011-architecture-rules-as-adl.md), [0017](0017-architecture-checks-with-cargo-pup.md));
- naming rules;
- the dependency policy ([0018](0018-dependency-policy.md));
- gitflow and Conventional Commits ([0012](0012-gitflow-branching.md)).

cargo-pup only reads Rust, so Kotlin needs its own checkers behind the same rules.

## Considered Options
- **Architecture checks:**
  - [ArchUnit](https://www.archunit.org/) (1.x, the JVM standard, reads compiled Kotlin);
  - Konsist (Kotlin-native, pre-1.0);
  - our own source scanner.
- **Style and clean-code checks:**
  - detekt (1.x) with its ktlint formatting rules;
  - ktlint alone;
  - Android Lint only.

## Decision
- **Hexagonal inside the app** (`android/app`, package `app.mapsloth`):
  - **`ui`:** Compose screens and components. Driving side: renders view state, sends intents, no behaviour of its own ([0098](0098-a-session-layer-shared-by-the-uis.md)).
  - **`bridge`:** the only package that touches the UniFFI-generated bindings ([0101](0101-uniffi-for-the-kotlin-bridge.md)). It exposes the session to `ui` as Kotlin types (state flows, intents).
  - **`platform`:** driven adapters for what only Android has: the storage permission, sharing, `PrintManager`, the secret store over Android Keystore, the pen. It implements UniFFI callback interfaces for the session's ports.
  - **`app`:** the activity, the Android composition root ([0100](0100-one-composition-root-per-platform.md)).
- **Rules in ADL, checked by ArchUnit:**
  - `docs/architecture/android.adl` states the package rules: `ui` doesn't depend on `platform` or the generated bindings; `platform` doesn't depend on `ui`; only `bridge` uses the bindings; nothing depends on `app`.
  - `naming` rules get a Kotlin part: implementations of a port are named after it, and screens end in `Screen`.
  - Each ADL has exactly one rules file `android/app/src/test/kotlin/app/mapsloth/architecture/<Name>Rules.kt`, with one ArchUnit test per `ASSERT`, the line quoted verbatim, and the ADL's SHA-256 in its header. The existing traceability check in `xtask` covers these files too.
  - A violating fixture in `android/arch-fixtures` proves every rule fires, like `xtask/fixtures/violating`.
- **Clean code:** detekt (with its ktlint formatting rule set) and Android Lint. The configuration is committed and matches the Rust lints in spirit: complexity and length limits, no magic numbers outside theme and tokens, no unused code, no wildcard imports, warnings as errors.
- **One gate:** `cargo xtask check` runs `./gradlew check`: detekt, Lint, the ArchUnit rules, the parity check ([0099](0099-ui-parity-through-the-session-contract.md)) and the unit and Robolectric tests. It runs when `android/` exists and the Android SDK is installed. CI always has it, so `xtask check` there fails without it.
- **Same process:**
  - ADRs for Android decisions;
  - new Gradle dependencies follow ADR-0018, one ADR per pre-1.0 library;
  - Conventional Commits with the scope `android` or the feature;
  - the user guide and changelog updated in the same PR.

## Consequences
- Kotlin code is held to the same standard and checked in the same command as Rust.
- ArchUnit checks compiled classes, so the rules see what Kotlin really depends on, including through inline functions.
- Contributors need the Android SDK to run the full check locally; CI runs it always.
