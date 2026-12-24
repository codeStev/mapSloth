# 0113. Parity covers panels, queries and the bridge

- Status: Proposed
- Date: 2026-12-24
- Refines: [0099](0099-ui-parity-through-the-session-contract.md) and [0107](0107-a-shrink-only-android-backlog.md) (what `xtask parity` scans)

## Context
The scan of [0099](0099-ui-parity-through-the-session-contract.md) compares the UIs by the session's intents, events and view-state fields. With the Android backlog empty it reported no gaps, yet a comparison by hand found some:
- **Panel actions:** `Intent::Panel` was used, but the app never sent `PanelEvent::Remove` or `PanelEvent::Drop`, so nothing could be taken out of a tool's list or replaced.
- **Marks:** the desktop built the notes' markers from the scene itself, so no session item was missing on Android; the notes just weren't there.
- **Queries:** where an asset is stored and what sending writes are methods of the session the desktop calls. Methods weren't compared.

## Considered Options
1. **Scan more of what the UIs share:** the plugin API's panel types, the session's public methods and the Android bridge, and keep UIs from reading the scene.
2. Screenshots of both UIs side by side: they differ by design, and nothing would fail a build.
3. More scenarios only: they prove what they press, not what nobody thought of.

## Decision
Option 1. `cargo xtask parity` also checks:
- **Panels and overlays:** each UI draws every `Widget`, `Shape` and `Cursor`, reads the fields of the widgets, `Panel`, `AssetItem`, `ListRow` and `Style`, and sends every `PanelEvent`. On the desktop, matching on a panel event doesn't count as sending it.
- **Queries:** a public method of `Session` that one UI calls, the other calls too, directly or through another method of the session. On Android the bridge calls them. A method neither calls is for services and tests.
- **The bridge:** Kotlin uses every function of `MapSloth` and every field of the bridge's records, except those it fills in.
- **The scene:** a UI reads only the size, grid, darkness and level name off the scene. Anything drawn or marked on the map comes from the session, where the scan sees it.
- **Partial differences:** `partial = true` in a `[[difference]]` declares an item a UI uses but does less with, such as door sounds, which Android answers with a message.

Test modules don't count as use.

## Consequences
- Run on the code before the notes and panel actions were added, the scan names each of these gaps.
- It found two more, fixed with this decision: the app didn't start a new search at the top of the list, and it offered importing while an import ran.
- `ui-parity.toml` grows by the methods only one UI needs, each with its reason.
- The scan still goes by names. It doesn't see a feature that lives in a `.slint` file or a composable alone, nor whether an item is used well; scenarios ([0108](0108-scenario-tests-as-semantic-actions.md)) and reviews cover that.
