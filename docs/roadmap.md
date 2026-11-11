# Roadmap

Scope decided in [ADR-0013](adr/0013-mvp-scope-and-platforms.md).

## MVP (v0.1)
**In scope**
- Open/save `.slothmap` (hash + pack references, no bundling, graceful missing-asset handling); autosave with recovery copies (ADR-0029).
- Pack import (`.dungeondraft_pack`, image folders), indexed in place (ADR-0023). `.slothpack` import comes with the pack builder right after v0.1.
- Virtualized asset browser that stays fast with 100k+ assets; tag/category search.
- Viewport: pan/zoom, square grid, layers (visibility, opacity, order).
- Tools: select/transform, place, scatter, wall, door/window, light, floor/terrain brush, notes. Undo/redo throughout.
- Basic 2D vision/light preview.
- Export: Foundry VTT and Universal VTT.
- Linux and Windows builds.

**Out of scope for v0.1:** Roll20, fluids, portals and cross-map links, scene states/triggers, hex grids, `.dungeondraft_map` import, WASM mods, pack builder, paths/roads, macOS. (Fluids, portals, hex grids, Dungeondraft map import, paths and the Roll20 path via `.dd2vtt` were built early anyway; see below.)

## Phases
| Phase | Content | Status |
|---|---|---|
| 0 — Foundations & spikes | Gitflow, render spike (ADR-0014), UI prototypes (ADR-0015), Cargo workspace per ADR-0002, ADL rules + cargo-pup (ADR-0017), traceability tests, CI (Linux + Windows, pup, cargo-deny) | done with `feature/workspace-foundation` |

## MVP milestones
Each milestone is a set of `feature/*` branches into `develop`; each is a usable vertical slice through all layers.

| # | Milestone | Content | New ADRs |
|---|---|---|---|
| M1 ✅ | Walking skeleton | Slint shell (toolbar, panels, map area) with the OpenGL underlay; grid; pan/zoom; domain `Scene`/`Layer`/`Object`; `Command` bus with undo/redo; place a synthetic object; save/load `.slothmap` v1 subset (grid, layers, objects, asset refs) with round-trip tests | `glow`, `serde`/`serde_json`, `zip`, `uuid` |
| M2 ✅ | Huge packs (core thesis) | Content-addressed asset store + SQLite index; `.dungeondraft_pack` and folder importers; background thumbnail decoding; asset browser with search and tags; Select tool (select, move, rotate, scale, multi-select, delete; separate from the Pan tool); texture streaming (slots, mips, LRU); missing-asset placeholders; the regression benchmark moved to after the MVP | `rusqlite`, `image` |
| M2.5 ✅ | Colorable assets | Tint and color-mask support (`tint`, `colorMask.primary`) so Forgotten Adventures "colorable" assets render in their chosen colors instead of raw red masks; color palette for new objects and recoloring the selection | — |
| M2.6 ✅ | Transform & snapping | **Transform handles** on the selection: drag corners to scale (Shift keeps proportions), drag a rotation handle for free rotation (Shift = 15° steps), optional numeric position/rotation/scale in an inspector (deferred to M7 polish). **Snapping** with a snap-mode switch (off, grid cells, half cells, cell corners/edges) for placing and moving, plus **object snapping**: edges and centers of nearby objects attract while dragging (with alignment guides), so modular assets (fences, tiles, furniture rows) line up. **Drag-and-drop placement**: drag an asset from the browser onto the map, with a live preview at the cursor that follows snapping; dropping places it (one undo step), Esc or dropping outside the map cancels | — |
| M2.7 ✅ | Asset categories | Browse the library by **category** (objects, terrain, walls, paths, portals, lights, materials, patterns, …), by **pack**, and by Dungeondraft **tags and tag sets** (e.g. "[FA] Decor" → "[FA] Rugs"), as a collapsible tree/filter sidebar in the asset panel; filters combine with the text search and show counts | — |
| M3 ✅ | Floor fills | Tiled floor/area fills (polygon or rect + tileable texture from packs) so maps aren't empty. Fill tool (drag a rectangle or click a polygon), "Fill map", select and delete fills. Follow-ups: larger texture slots for fill textures, editing fill scale/tint and outlines, holes | [0026](adr/0026-floor-fills-in-the-map-format.md) |
| M4 ✅ | VTT semantics | Walls (polyline tool, blocking values) that **snap together**: endpoints join existing wall ends and corners, new walls can start on any wall segment, and connected walls stay joined when moved; doors/windows **snap onto wall segments** (as spans); wall-mounted objects (torches, banners) snap to walls; lights, 2D vision/light preview, keyed notes | — |
| M5 ✅ | Export | CPU bake at a chosen px/cell (up to 16384 px per side, ADR-0027); Universal VTT (`.dd2vtt`), Foundry VTT scene JSON + PNG background, and plain PNG exporters. Follow-ups: tiled bake for very large maps, `vttExportBaked` license check once packs carry licenses, notes as Foundry journal pins, golden files from real VTT imports | [0027](adr/0027-cpu-baking-and-exporters.md) |
| M6 ✅ | Terrain | Splat-based terrain painting with brushes and blending (4 slots, soft brush, Terrain tool 9, GPU and baked); Scatter tool (0); Layers panel (show/hide, place on Overhead/GM) | [0028](adr/0028-painted-terrain-as-splat-map.md) |
| M6.5 ✅ | Liquid brushing | Liquid tool (L): water, lava, swamp and acid painted with a soft brush (Shift erases) on a smooth field whose contour becomes the spec's `fluids` (polygons with holes, type, depth, flow, gameplay tags; ids kept while painting); animated surfaces with depth tint and shore foam; baked into exports; Foundry regions with tags in flags. Follow-ups: per-area depth/flow editing, custom liquid styles, Foundry region behaviors | — |
| M6.9 ✅ | Tools on the plugin API | Give `mapsloth-plugin-api::Tool` real methods (input events, preview overlay on the map, tool panel options, status hint, commands through the editor) and move all built-in tools onto it, so the API is proven by them as ADR-0007 requires: simple tools first (Light, Note, Door, Pan), then the brushes (Terrain, Scatter, Liquid), then Place, Fill, Path, Portal, Stamp, Wall and Select. The Slint UI only routes input to the active `Tool` and renders what it describes | [0036](adr/0036-tool-interface.md) |
| M7 | MVP polish → v0.1 | Autosave (done: recovery copies, ADR-0029), settings (done: tool and view options in `settings.json`), packaging (done: AppImage and Windows zip, release workflow publishing tags to GitHub releases, ADR-0037; MSI and an `.exe` icon later), docs (user guide exists; final pass open), `release/0.1.0` (open) | [0029](adr/0029-autosave-with-recovery-copies.md) |

Order: the core thesis first (M2). A cheap floor fill (M3) makes maps usable for dogfooding. Format and baking risks get validated (M4–M5) before the render-heavy terrain work (M6).

## After the MVP
- **Android / tablet spike** (after v0.1, on a feature branch per ADR-0016): run MapSloth on an Android tablet for drawing with a pen. The core, file format and OpenGL ES 3.0 renderer are already portable. The spike gets the app running with a sample map via Slint's Android backend and checks: Slint's Android maturity against the library policy (ADR-0018), how pen and touch events arrive (pressure for brush strength?), two-finger pan/zoom, Android file access for maps and packs (no `rfd` there), a smaller texture budget for tablet GPUs, and frame times. If it's viable: an ADR extending the platforms (ADR-0013), on-screen replacements for keyboard shortcuts and modifiers, a tablet layout, and APK builds in CI.
- **v0.2:** Roll20 (researched: Roll20 imports Universal VTT natively, so the `.dd2vtt` export is the Roll20 path; follow-ups: smaller images (WebP), windows, a test import; see [research/roll20.md](research/roll20.md)), hex grids (done: grid menu, hex lines, hex snapping, Foundry grid types), paths/roads (done: Path tool P, ADR-0030), Dungeondraft map import (done for all levels: objects, walls/doors, patterns, terrain, water, lights; follow-ups: roofs, paths, caves, texts).
- **v0.3:** Portals and multi-map links (done), levels (done: per-level art, map-wide walls/lights with level sets, ADR-0032; per-level export as Foundry v14 Scene Levels and one UVTT/PNG file per level, Dungeondraft import of all levels, portals between levels with Foundry v14 Change Level/Teleport Token regions, ADR-0033), prefabs/stamps (done: Stamp tool K, objects with their lights, ADR-0034; follow-ups: walls/fills in prefabs, free rotation, sharing prefabs), scene states/triggers, rich notes.
- **Map collections** (v0.3 or later): group the maps of one setting or campaign into a **collection** with nested **subcategories** (e.g. "Saltmarsh" → "Town", "Dungeons"), so related maps can be edited one after another. A collection sidebar lists its maps by category, and clicking one switches to it fast (unsaved changes kept or autosaved, recent maps kept warm in memory so their textures don't reload). New maps can be created straight into a category, and a standalone map can be added to a collection quickly (from the sidebar, the File menu or by dropping the file). Maps stay ordinary `.slothmap` files that still open on their own; the collection only references them. Portals between maps of a collection could use it to find their targets. **Export and import as one `.slothcollection` file** for sharing or backing up a campaign: the file packs the collection with all its maps and categories, and importing unpacks it into standalone `.slothmap` files plus the collection again; assets stay references, never bundled (ADR-0008). Needs an ADR: how the collection is stored while working (a collection file with relative paths to its maps, or a folder convention), the `.slothcollection` layout (ADR-0003 naming), what happens to moved or missing maps, and whether a collection can hold shared settings (grid, style, packs).
- **Pack builder** (first after v0.1, moved up from v1.0): build packs from images and folders (names, tags, tag sets, categories, colorable, wall-mounted, licenses incl. `vttExportBaked`) and write `.slothpack` and `.dungeondraft_pack`; MapSloth imports `.slothpack` like Dungeondraft packs.
- **First public release** (v0.1 stays internal): choose MapSloth's license (affects which Slint license applies; the workspace says `LicenseRef-undecided` until then) verify that the app runs on Windows without a Windows machine (software OpenGL in CI, or testers), and parser fuzzing (cargo-fuzz for zip, `.slothmap`, `.slothpack`, Dungeondraft PCK and maps; [ADR-0035](adr/0035-parser-fuzzing-after-v0-1.md)).
- **Performance benchmark** (moved from M2; for catching regressions and later tuning): a generator for a synthetic 100k-asset pack; indexing, startup and search timings in CI (stable without a GPU), reported on PRs first and gating `develop`/`main` once the numbers prove stable (ADR-0010); frame times as a local benchmark, since CI runners only have software OpenGL.
- **v0.4 — Modding:** freeze `mapsloth-plugin-api` as 1.0; WASM runtime (wasmtime, component model, WIT), capability permissions, mod manager UI, example mods.
- **MCP server plugin** (first official plugin; first version done early: service plugins on the plugin API with a main-thread `Host`, `mapsloth-mcp` with `rmcp` over streamable HTTP on localhost, opt-in toolbar switch; tools to inspect the map, search assets, place/transform/recolour/select/delete objects, draw walls, add/edit doors, lights and notes, fills, paths, terrain and liquid painting, levels, portals incl. stairs, deleting elements, undo/redo and screenshots with a wall/light overlay, ADR-0038, ADR-0039). Follow-ups: a stdio bridge for stdio-only clients, permissions once the plugin capability model exists (v0.4).
- **v1.0:** macOS, extract shared crates into a suite-wide repo.

## Open questions (resolved in Phase 0 via ADRs)
- ~~Render path~~ decided in ADR-0014 (own OpenGL renderer); ~~UI toolkit~~ decided in ADR-0015 (Slint). Open: GL binding crate (`glow` vs. `gl`), decided with M1.
- Suite brand vs. `sloth` naming for the shared format.
- ~~Roll20 export feasibility~~ researched: Roll20 imports UVTT ([research/roll20.md](research/roll20.md)).
- ~~Foundry target version~~ v14 and later only (Scene Levels, ADR-0032).
- GPU texture format policy.
- ~~Architecture test library~~ decided in ADR-0017 (cargo-pup).
