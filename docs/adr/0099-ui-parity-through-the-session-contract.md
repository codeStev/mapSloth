# 0099. UI parity through the session contract

- Status: Accepted (by the project owner on 2026-12-19)
- Date: 2026-12-19

## Context
With two UIs ([0097](0097-android-tablets-with-a-native-compose-ui.md)), a feature built in one and forgotten in the other makes them drift. The project owner wants parity enforced by architecture tests, not by discipline:
- **Same PR:** a feature lands in both UIs in the same PR.
- **Escape hatch:** ordinary builds must still work while a feature is half done, for manual tests.

## Decision
Parity is a gate in `cargo xtask check`, which runs before pushing, in CI on every PR, and in `release.yml` before building. It checks:

1. **Behaviour only in the session ([0098](0098-a-session-layer-shared-by-the-uis.md)):** ADL rules forbid the UI crates any dependency on application, domain, plugin API, tools or adapters.
2. **One API:** Kotlin's bindings are generated from the session's own types ([0101](0101-uniffi-for-the-kotlin-bridge.md)). An xtask check forbids own JNI code in the Android app.
3. **Exhaustiveness, in test-only code:**
   - **Desktop:** a `#[cfg(test)]` parity module in `mapsloth-ui-slint` destructures every view-state struct without `..` and matches every `Intent` and `Event`.
   - **Android:** a `parity` source set with exhaustive `when`s over the generated sealed types, compiled by `./gradlew parityCheck`.

   A new field, intent or event fails until both UIs handle it.
4. **`xtask parity`:** scans both UIs:
   - every `Intent` variant is sent;
   - every view-state field is read;
   - every **semantic element id** is declared (Slint `accessible-id`, Compose `testTag`). The ids come from one registry generated from the session.
5. **Scenario tests:** written once in a shared format and run three times:
   - on the session (Rust, headless);
   - on the desktop window (Slint's testing backend);
   - on the Compose UI (Robolectric, no device).

   Steps address elements by semantic id.
6. **`ui-parity.toml`:** lists the only allowed differences, each with a platform and a reason. Examples: *Show in folder* and MCP on desktop; the share sheet and the system print dialog on Android. Anything undeclared fails. There are no "pending" entries: a feature lands in both UIs in the same PR.

**Building regardless:**
- `cargo run`, `cargo build` and Gradle's debug build never run these checks, so half-done features can always be tried by hand.
- `cargo xtask check --parity=warn` turns checks 3–5 into warnings locally. It **refuses to run when `CI` is set**, so nothing with gaps merges or is released.

This is an architecture rule beyond ADL (it spans Kotlin). It lives in `xtask/src/parity.rs`, next to the ADL rules ([0011](0011-architecture-rules-as-adl.md), [0017](0017-architecture-checks-with-cargo-pup.md)), and `xtask/fixtures` gets a violating case for each check.

## Consequences
- Every feature PR touches the session, both UIs and one scenario.
- The two UIs can still look different (their own layouts, Material 3 on Android). What has to match is what they can do and how it behaves.
- Differences are visible and reviewed, in one file.
- CI gets an Android job (Gradle, Robolectric) ([0102](0102-android-build-and-release.md)).
