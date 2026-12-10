# 0087. Window tests on Slint's testing backend

- Status: Accepted
- Date: 2026-12-10

## Context and problem statement

The Slint adapter tested its logic without a window (ADR-0010, `docs/testing-strategy.md`). A whole class of bugs lives between the window and that logic, though: on 2026-12-10, *File › Update in Foundry VTT* without a connection crashed. Its Rust handler held the UI state and invoked a window callback (`ui-command`) whose own handler borrowed the state again ("RefCell already borrowed"). Unit tests can't see that, and headless runs of the real app are manual. Catching such bugs needs the real `MainWindow` with its callbacks, without a display or OpenGL.

Slint provides this as `i-slint-backend-testing`: a platform without a display, with simulated time, an event loop that runs queued work, and a search API for elements by their accessible label. The crate carries Slint's own version (1.x) but builds on Slint's internals, so it has to match Slint's version exactly. Its licence is Slint's.

## Decision

- `i-slint-backend-testing` becomes a **dev-dependency** of `mapsloth-ui-slint`, pinned to Slint's exact version (`=1.18.1`, workspace dependency, no default features). It moves with Slint, upgraded together.
- `run()` is split: `build()` makes the window and connects every callback (everything but drawing the map), `run()` selects the OpenGL backend, builds, hooks up the renderer (`render::connect`) and runs. Window tests call `build()` with in-memory ports and fakes (`src/window_tests.rs`).
- Slint keeps its context per thread, but the event loop it hands work to can be set up once per process. All window tests therefore run on one test thread that owns the testing backend (`on_ui_thread`); each `#[test]` stays separate. `settle()` runs what was handed to the event loop (e.g. a dialog opened later).
- Finding elements by label needs the Slint compiler's debug info: `build.rs` turns it on for the `debug` profile only, so release builds don't change.
- First tests: *Update in Foundry VTT* without a connection opens *VTT connections*, without a world the export dialog; a renamed connection shows in the menu at once; *Check connection* says what to enter.

## Consequences

- Bugs between window and logic (borrow conflicts, callbacks not refreshing what they change) can be tested without a display, in CI.
- Upgrading Slint means upgrading the testing crate to the same version in the same change.
- The map itself isn't drawn in window tests (no OpenGL); visual checks stay headless runs of the app.
- Debug builds carry the Slint compiler's debug info (slightly larger generated code).
