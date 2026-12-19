# 0098. A session layer shared by the UIs

- Status: Accepted (by the project owner on 2026-12-19)
- Date: 2026-12-19

## Context
`mapsloth-ui-slint` holds about 13,500 lines of Rust. Much of it isn't Slint-specific; it's the app's behaviour while editing:
- the open document with selection, camera and clipboard;
- tool hosting and input routing (`hosted.rs`, `input.rs`);
- autosave;
- the asset grid, filters and stamps;
- levels and layers;
- export, print and VTT jobs;
- the *Ready for the VTT?* checklist;
- the command palette.

A second UI ([0097](0097-android-tablets-with-a-native-compose-ui.md)) needs exactly this behaviour. Copying it would let the two UIs drift.

## Considered Options
1. Each UI keeps its own copy of the behaviour.
2. Move the behaviour into the application crate.
3. A new crate between the application and the UIs: **`mapsloth-session`**.

## Decision
Option 3. `mapsloth-session` is the driving side's shared logic. It depends on `mapsloth-application`, `mapsloth-domain` and `mapsloth-plugin-api`, and on no UI toolkit and no adapter. The ports come in from the composition root, as today.

**Its contract:**
- **In:**
  - one `Intent` enum: everything a user can do (pick an asset, pick a tool, pointer input on the map, undo, export, …);
  - plus calls for drawing (`draw(frame target)` hands the session's `Viewport` the GL context of the UI).
- **Out:**
  - **view-state snapshots:** plain structs a UI renders as they are (tool panel widgets, inspector rows, library page, layers tree, status, overlays);
  - **`Event`s** for one-off things (ask a question, show an error, share a file, open the system print dialog);
  - **a change signal**, so a UI knows when to read snapshots again.
- **A command registry:** id, label, icon, enabled, shortcut for every action, from which both UIs build their menus, palette and app bar.
- **Tool panels:** stay data ([0036](0036-tool-interface.md)) and are passed through as view state.
- **Plain data:** view state and intents hold only plain data (numbers, strings, ids, `Vec`s), so they cross the Kotlin bridge as they are ([0101](0101-uniffi-for-the-kotlin-bridge.md)).

**ADL (`hexagonal.adl`):**
- a new domain `Session` (`mapsloth_session`) with no dependency on adapters or the composition roots;
- the UI adapters (`mapsloth_ui_slint`, `mapsloth_android`'s UI bridge) depend on `Session` and on no `Application`, `Domain`, `PluginApi`, tools or other adapters.

The move happens in small, behaviour-preserving steps, in this order:
1. document, files and autosave;
2. tool hosting;
3. selection, editing and clipboard;
4. assets and stamps;
5. levels and layers;
6. export, print and VTT;
7. the checklist and the command registry.

The window tests ([0087](0087-window-tests-on-slints-testing-backend.md)) guard each step.

## Consequences
- The desktop UI becomes a view: view state onto `MainWindow` properties, widget callbacks into intents.
- Behaviour gets tested headless in `mapsloth-session`, without a window.
- A large refactor before Android shows its first screen. Desktop features pause or go through the session while it runs.
- The session API is the one place behaviour is defined. That's what [0099](0099-ui-parity-through-the-session-contract.md) builds on.
