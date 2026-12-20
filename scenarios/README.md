# Scenarios

UI scenario tests ([ADR-0099](../docs/adr/0099-ui-parity-through-the-session-contract.md), [ADR-0108](../docs/adr/0108-scenario-tests-as-semantic-actions.md)): each `*.scenario` file runs three times, on the session (Rust), the desktop window (Slint's testing backend) and the Android app (Compose on Robolectric).

Steps address elements by their semantic id, listed in `crates/mapsloth-session/src/scenario.rs` (`ELEMENTS`):

- `press <id>`: presses an action (a button, a menu entry).
- `answer save`: the next question where to save takes the suggested name. Written before the step that asks.
- `expect <id> "<text>"` or `expect <id> starts "<text>"`: what a text shows.

Lines starting with `#` are comments. A new element goes into `ELEMENTS`, gets a Compose `testTag` and an arm in the desktop's scenario driver (`crates/mapsloth-ui-slint/src/scenario_tests.rs`); `cargo xtask parity` checks both.
