# 0108. Scenario tests as semantic actions

- Status: Proposed
- Date: 2026-12-20
- Refines: [0099](0099-ui-parity-through-the-session-contract.md) (point 5, scenario tests, and the semantic element ids of point 4)

## Context
[0099](0099-ui-parity-through-the-session-contract.md) wants scenario tests written once and run three times: on the session, on the desktop window (Slint's testing backend, [0087](0087-window-tests-on-slints-testing-backend.md)) and on the Compose app (Robolectric). Steps address elements by semantic id, from one registry. It left open what a step is. The UIs reach the same feature differently: *New map* on the desktop is a menu entry with a size popup; on Android it's a button that makes a map of a default size. Saving asks where on the desktop; Android saves into `Documents/MapSloth` without asking.

## Considered Options
1. **Semantic actions:** steps say what the user does with an element (`press new-map`, `answer save`, `expect title "…"`). Each runner has a small driver that turns them into its UI's gestures and dialogs; the session runner sends the intent the UIs send.
2. Intent-level scenarios: steps are intents and view-state checks. The UI runners would only check that ids exist, without testing the UIs' own flows.
3. Waiting until Android can edit (phase 3). Rejected by the project owner: the runners come with the skeleton.

## Decision
Option 1, chosen by the project owner.
- **Files:** `scenarios/*.scenario` at the repository's root, one step per line, `#` comments (`scenarios/README.md`):
  - `press <id>`;
  - `tool <tool id>` (switches to one of the session's tools) and `tap <x>,<y> …` (taps the map at grid points; each runner turns them into its screen positions through the session's camera);
  - `answer save` (the next question where to save takes the suggested name, in the runner's folder), written before the step that asks;
  - `expect <id> "<text>"` and `expect <id> starts "<text>"`.
- **The registry:** `mapsloth_session::scenario::ELEMENTS`, each element an id, a kind (action or text) and what it is. The Rust parser (`scenario::parse`) rejects ids not in it, or used as the wrong kind. Kotlin's parser is a few lines in the test.
- **Runners:**
  - **Where:** the session and desktop runners live in `mapsloth-scenarios`, a test-only crate in the ADL's `App` domain (chosen by the project owner). Like a composition root, it wires the real tools and adapters through `mapsloth-wiring` into a temporary folder. The session and the UI crates still name neither.
  - **Session** (`mapsloth-scenarios/src/session.rs`): sends each press's intent to a session wired as the apps wire it and answers questions from the replies.
  - **Desktop** (`mapsloth-scenarios/src/desktop.rs`): drives the real window through `mapsloth-ui-slint`'s `testing` module (its `test-support` feature). Menu commands go through `ui-command`, buttons are clicked by accessible label, the map through its press and release callbacks. Questions are answered from the scripted replies, never with a native dialog. The window gets the `Services` from the runner, so the UI crate stays free of adapters. Slint's testing backend becomes an optional dependency of the UI crate, never in a build.
  - **Compose** (`android/app/src/test/…/ScenarioTest.kt`): Robolectric with Compose's test rule over the real Rust session. It uses a host build of `mapsloth-android` (`cargo build`), which the generated bindings load through JNA's `jna.library.path`. Elements are found by `testTag`.
- **Strictness:** the Rust runners fail on a question no reply answers and on a reply left over. Compose fails on a question left in its queue. `answer save` needs no reply on Android, which saves without asking.
- **Marking:** `xtask parity` checks that every element has a Compose `testTag("<id>")` and an arm `"<id>" =>` in the desktop's driver. Tools are tagged `tool:<id>` in the Compose rail.
- **Running:**
  - the Rust runners run with `cargo test` (`-p mapsloth-scenarios`);
  - the Compose runner runs with `./gradlew testDebugUnitTest`, in CI's Android job and in `cargo xtask check --full` where `ANDROID_HOME` is set.
- **Screen:** Compose runs on a landscape tablet screen (`w1280dp-h800dp`), as the app is designed for.
- **Toolchain:** Robolectric emulates Android 16 (SDK 36) only on Java 21 or newer. The test task runs on a Java 25 toolchain, while the build stays on Java 17. CI installs both.

## Consequences
- Every feature PR adds or extends a scenario. The steps it needs become elements in the registry, tagged in Compose and handled in the desktop driver.
- The drivers are where the UIs' flows differ (a popup here, a default there). They stay small: one arm per element.
- Robolectric, Compose's test rule and JUnit are test-only Gradle dependencies. They're not in the APK, and the licence check reads only what the APK contains.
