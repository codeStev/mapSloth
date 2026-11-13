# 0036. The `Tool` interface: built-in tools as plugins

- Status: Accepted (decided by the project owner on 2026-11-11), amended by [0055](0055-tool-interaction-conventions.md) (tool interaction conventions)
- Date: 2026-11-11

## Context
[0007](0007-plugin-traits-from-day-one.md) requires built-in features to use the plugin traits, so the plugin API is proven before mods arrive (v0.4). Exporters and importers do. Tools don't: `mapsloth_plugin_api::Tool` is an empty trait, and all 14 tools live in `mapsloth-ui-slint` — one `match` over the tool in `input.rs`, their drafts and element selections in the UI's `State`, a hand-written panel per tool in `main.slint`, overlays as SVG path properties. A plugin can't add a tool, and the trait would be designed without users. Every new tool feature makes the later move more expensive. The MCP server plugin needs the same access.

## Considered Options
1. **Full tool interface with data-described panels:** the trait covers input, keys, preview overlay and the tool panel; panels are a list of widgets that the UI renders generically.
2. **Input and overlay only:** the trait covers input and overlay; each tool keeps a hand-written Slint panel. Less work, but plugin tools could never have options, which defeats 0007.
3. **Keep tools in the UI and relax 0007** with a superseding ADR. Cheapest now; the API is designed at v0.4 without users.

## Decision
Option 1.

**Trait.** `mapsloth_plugin_api::Tool` (implementors named `*Tool`, `naming.adl`):
- Identity: `id` (stable, e.g. `"mapsloth.wall"`), `name`, `shortcut` (optional key), `hint` (status bar help).
- Life cycle: `activate`, `deactivate` (drop drafts, close open transactions).
- Input in grid units: `pointer(cx, PointerEvent)` for press, drag, release and hover (button, world point, screen point, Shift/Ctrl/Alt); `wheel(cx, …)`; `key(cx, ToolKey) -> Handled` (Enter, Esc, Delete, characters). Unhandled keys fall back to the host.
- Feedback: `overlay(view) -> Vec<Shape>` and `panel(view) -> Panel`, plus `panel_event(cx, PanelEvent)` when a widget changes.
- `drop_asset(cx, …)` for an asset dragged from the browser onto the map or onto a panel widget.

**Context.** Each call gets a `ToolContext`; read-only calls (`overlay`, `panel`) get a `ToolView`. Both give the scene, the current level, the shared selection, the camera (screen ↔ grid, zoom for pick distances), snap settings (with Ctrl applied), the picked asset and palette color, and asset facts (size, colorable, wall-mounted). `ToolContext` adds the editor: tools change the scene **only** through `execute(Command)` and transactions ([0006](0006-command-based-editing.md)), usually via the existing application use cases (`walls::`, `doors::`, …); plus new ids, the status message, and camera moves (Pan tool). Ports a tool needs beyond that (e.g. `PrefabStore` for Stamp) are passed to its constructor by the composition root.

**Shared selection.** The selection moves out of the UI into `mapsloth-application` and covers every element kind (objects, walls, doors, lights, notes, paths, fills, portals), so Select, Door and Light share it and panels can show the selected element.

**Overlay shapes** are in grid units; the UI converts and styles them: lines and polylines, polygons, dots, circles (brush), rectangles (box), guides, labels (e.g. door width), selection handles, and ghost scenes (a see-through preview of a small scene, e.g. the stamp). Styles are a closed set (draft, next segment, highlight, warning, notice, selection), so all tools look alike.

**Panels** are a list of widgets with ids: caption, hint, menu, slider, toggle, button, text field (single and multi-line), number field, color, asset slot (thumbnail, accepts dropped assets) and asset list (rows with thumbnail, select, remove, accepts drops). The Slint UI renders them with one repeater. Element inspectors for the selection (wall, door, light, note, portal) use the same widgets and are built-in code in `mapsloth-tools` until the plugin API offers them.

**Crates.** New crate `mapsloth-tools` holds the built-in tools; it depends on `mapsloth-plugin-api`, `mapsloth-application` and `mapsloth-domain`, never on Slint, OpenGL, SQLite or file formats (added to `hexagonal.adl` as an adapter and to `external-libraries.adl`'s pure crates). `mapsloth-app` registers the tools. `mapsloth-ui-slint` builds the toolbar from the registry, routes input to the active tool (right/middle drag and zoom stay with the host), draws overlays and panels, and keeps global shortcuts (undo, save, tool keys, F, G, V).

**Migration** in steps, one PR each, with the old and new paths side by side until the last step: the trait, context, overlay and panel rendering with Pan, Light, Note and Door; then Terrain, Scatter, Liquid; then Place, Fill, Path, Portal, Stamp; then Wall and Select, and the `Tool` enum and legacy input code go.

## Consequences
- The plugin API is proven by 14 real tools before v0.4; mods (and the MCP plugin) can add tools with options and previews.
- Tool logic becomes testable without Slint: tests drive a tool with pointer events against a scene and check commands, overlay and panel.
- The panel widget set limits what tools can show; rich panels (terrain slots, scatter list, note editor, prefabs) set its scope, and new widgets need an API change.
- Panels may look slightly different after the move, because they are generated; the user guide is updated per step.
- During the migration the UI carries both input paths.
- `naming.adl` already covers `*Tool`; `hexagonal.adl` and `external-libraries.adl` change with their rules files.
