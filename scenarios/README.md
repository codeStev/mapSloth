# Scenarios

UI scenario tests ([ADR-0099](../docs/adr/0099-ui-parity-through-the-session-contract.md), [ADR-0108](../docs/adr/0108-scenario-tests-as-semantic-actions.md)): each `*.scenario` file runs three times, on the session and the desktop window (Slint's testing backend), both in `crates/mapsloth-scenarios` with the real tools and adapters, and on the Android app (Compose on Robolectric).

Steps address elements by their semantic id, listed in `crates/mapsloth-session/src/scenario.rs` (`ELEMENTS`):

- `press <id>`: presses an action (a button, a menu entry).
- `tool <tool id>`: switches to a tool, e.g. `mapsloth.wall`.
- `tap <x>,<y> …`: taps the map at grid points, in order.
- `wheel <command id>`: picks the open tool wheel's entry that runs the command (`undo`, `tool:mapsloth.wall`; ADR-0105).
- `panel <widget id>`: presses a button in the active tool's panel (ids are the tool's, ADR-0036).
- `answer save`: the next question where to save or export takes the suggested name; `answer packs`: the next question which packs to import takes the packs in `packs/` (the runners copy them into their folder); `answer mod`: the next question which mod to install takes the example mod `mods/built/round-room.slothmod`; `answer allow`: the mod may be installed. Written before the step that asks.
- `expect <id> "<text>"`, `expect <id> starts "<text>"` or `expect <id> contains "<text>"`: what a text shows (`contains` for texts worded differently per UI, ADR-0109), waited for up to 10 s (background jobs such as an import).

`packs/` holds a synthetic pack (`synthetic.dungeondraft_pack`, written by `mapsloth-adapter-assets`' test `the_scenario_pack_is_current`; never a bought pack).

Lines starting with `#` are comments. A new element goes into `ELEMENTS`, gets a Compose `testTag` and an arm in the desktop's scenario driver (`crates/mapsloth-scenarios/src/desktop.rs`); `cargo xtask parity` checks both.
