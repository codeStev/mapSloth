# CLAUDE.md

MapSloth is a native Rust desktop battlemap editor (Slint UI with our own OpenGL map renderer as underlay), the first tool of a TTRPG suite whose tools each stand alone. It is built to stay fast with huge asset packs, opens Dungeondraft packs and maps, and exports to Foundry VTT and Universal VTT (Roll20 later). Status: MVP milestones M1–M6.5 are done; M7 (polish for an internal v0.1) is in progress, see the roadmap.

## Key documents
- [TTRPG_FORMAT_SPEC.md](TTRPG_FORMAT_SPEC.md) — map and asset pack data format. Its names `.mapx`/`.mapack` are working titles: read them as `.slothmap`/`.slothpack` ([ADR-0003](docs/adr/0003-file-format-and-crate-naming.md)). Portable/embedded mode does not apply ([ADR-0008](docs/adr/0008-no-asset-bundling.md)).
- [docs/architecture/overview.md](docs/architecture/overview.md) — hexagonal architecture, crates, ports, performance strategy.
- [docs/adr/README.md](docs/adr/README.md) — index of all Architecture Decision Records.
- [docs/testing-strategy.md](docs/testing-strategy.md) — test layers and CI expectations.
- [docs/roadmap.md](docs/roadmap.md) — MVP scope, phases, open questions.
- [CONTRIBUTING.md](CONTRIBUTING.md) — gitflow branching and commit conventions.
- [docs/user-guide.md](docs/user-guide.md) — tools, shortcuts, export, file locations (keep it in sync when tools or keys change).
- [CHANGELOG.md](CHANGELOG.md) — user-visible changes, under *Unreleased* until a release.

## Decisions at a glance
| Topic | Decision | ADR |
|---|---|---|
| Decisions | Every architecturally relevant decision is an ADR (MADR style, immutable, superseded by new ADRs). | [0001](docs/adr/0001-record-architecture-decisions.md) |
| Architecture | Hexagonal: adapters → application → domain. `mapsloth-app` is the only composition root. | [0002](docs/adr/0002-hexagonal-architecture.md) |
| Naming | `.slothmap`, `.slothpack`, namespace `app.mapsloth`; crates `sloth-*` (suite-shared) and `mapsloth-*` (app). | [0003](docs/adr/0003-file-format-and-crate-naming.md) |
| UI / rendering | Own instanced GPU renderer (OpenGL 3.3 / ES 3.0) behind the `Viewport` port. GPUI dropped. Only mature dependencies, no WebView. | [0014](docs/adr/0014-own-gpu-renderer-in-native-toolkit.md) |
| UI toolkit | Slint 1.x on the FemtoVG (OpenGL) backend; map drawn as underlay. Adapter crate `mapsloth-ui-slint`. | [0015](docs/adr/0015-ui-toolkit.md) |
| GPU / dialogs | OpenGL 3.3/ES 3.0 via `glow` (only stable Slint hook; Vulkan not reachable, not needed); native dialogs via `rfd`. | [0021](docs/adr/0021-glow-opengl-bindings.md), [0022](docs/adr/0022-rfd-native-dialogs.md) |
| Spikes | Spikes/prototypes live only on `feature/*` branches (`spikes/`) and never merge into `develop` or `main`. | [0016](docs/adr/0016-spikes-stay-on-feature-branches.md) |
| Model | Own in-memory domain model; file types are DTOs mapped in `mapsloth-adapter-file`. | [0005](docs/adr/0005-domain-model-separate-from-file-dtos.md) |
| Editing | Every scene mutation is an invertible `Command`. | [0006](docs/adr/0006-command-based-editing.md) |
| Modding | Plugin traits (`Tool`, `Exporter`, `Importer`, `AssetSource`) from day one, used by built-in features; WASM runtime in v0.4. | [0007](docs/adr/0007-plugin-traits-from-day-one.md) |
| File format libs | `serde`/`serde_json` (preserve order), `zip` (deflate), `uuid` in `sloth-format` and `mapsloth-adapter-file`; other adapters may use `serde`/`serde_json` for their own formats (ADR-0038, ADR-0053), the core never. Unknown fields kept losslessly via `extra` + domain `Opaque`. | [0020](docs/adr/0020-file-format-libraries.md), [0053](docs/adr/0053-serde-in-adapters-for-their-own-formats.md) |
| Floor fills | Top-level `fills` (polygon + tiled texture hash, scale, tint) on raster layers, below objects, grid above. | [0026](docs/adr/0026-floor-fills-in-the-map-format.md) |
| Export | Maps are baked on the CPU (`application::bake`) and written by `Exporter` adapters (`mapsloth-export-image/-uvtt/-foundry`). | [0027](docs/adr/0027-cpu-baking-and-exporters.md) |
| Terrain | One splat map per scene: any number of texture slots (up to 32) + base64 weights (one byte per slot per sample) in `map.json`, painted with a soft brush; any asset can be a slot texture (transparent border cut off, the base slot shows through see-through parts), or a slot is a plain colour (`colors`); weights may sum to less than 255 (transparent, erased), a level's terrain can be removed. | [0028](docs/adr/0028-painted-terrain-as-splat-map.md), [0045](docs/adr/0045-transparent-terrain.md), [0049](docs/adr/0049-any-number-of-terrain-slots.md), [0050](docs/adr/0050-objects-as-terrain-textures.md), [0051](docs/adr/0051-plain-colour-terrain-slots.md) |
| Paint sheets | Layers may hold paint sheets: splat maps like the terrain (texture or colour slots, transparent where unpainted), above the layer's fills and in its object order (under all objects, or right above a chosen one); terrain commands name a `Surface` (ground or sheet), `SetPaintCommand` adds/moves/removes sheets; layer field `paints`; Terrain tool's *Paint on* menu, *New sheet above selection*, Up/Down; MCP `layer`/`above` and `remove_paint`. | [0056](docs/adr/0056-paint-on-layers.md) |
| Autosave | Every 30 s, unsaved changes go to recovery copies in `<data dir>/recovery` (never the user's file); offered for restoring at startup. | [0029](docs/adr/0029-autosave-with-recovery-copies.md) |
| Paths | Top-level `paths` (points, width, texture hash, smooth, fade); geometry shared by renderer and bake. | [0030](docs/adr/0030-paths-in-the-map-format.md) |
| Levels | Each level owns its art; walls/lights/notes/portals are map-wide with level sets; the scene holds the current level's art, others in `other_levels`. | [0032](docs/adr/0032-levels.md) |
| Portals between levels | A same-map portal target may name its level; Foundry v14 export: same-spot stairs → `changeLevel` region on both levels, other links → `teleportToken` regions (absolute UUIDs). | [0033](docs/adr/0033-portals-between-levels.md) |
| Tools | Every tool implements `mapsloth_plugin_api::Tool` in `mapsloth-tools` (no Slint): pointer/key input in grid units, overlay shapes, data-described panels; edits only via commands; the UI routes input and renders. | [0036](docs/adr/0036-tool-interface.md) |
| Tool conventions | Click selects; panels show "New …" settings, then a "Selected …" section (the Select tool shows only that); Enter/last point finishes, Backspace takes a point back, Esc cancels (again: leaves the tool); Shift in brushes does the other mode; Shift/Alt + wheel turn what is put down; a clicked asset fills the tool's slot; new floors on the first Floor layer unless the Fill menu picks another; fields apply on Enter and on leaving; lengths in the grid's unit. API: `Widget::Number`, `Panel::selected_from`, `Tool::group`, `Tool::color_target`. | [0055](docs/adr/0055-tool-interaction-conventions.md) |
| Prefabs | A prefab is a small scene (selected objects + an explicitly selected light, around the origin) saved as `<id>.slothprefab` in the map format under `<data dir>/prefabs` (`PrefabStore` port, `FilePrefabStore`); stamping copies with new ids in one undo step. | [0034](docs/adr/0034-prefabs.md) |
| Releases | Linux AppImage (`packaging/linux/build-appimage.sh`, built on Ubuntu 22.04) and Windows zip; tags `vX.Y.Z` publish a GitHub release via `release.yml` (manual runs only build). | [0037](docs/adr/0037-release-packaging.md) |
| MCP server | Service plugins (`Service`, `Host::call` runs on the main thread) on the plugin API; `mapsloth-mcp` serves MCP (`rmcp`, streamable HTTP via `axum`) on `127.0.0.1:7350/mcp`, opt-in in the toolbar; `mapsloth-app --mcp-stdio` bridges stdio-only clients to it. Services can also save, open, create maps (`Host::call_documents`); MCP never drops work without an explicit option. | [0038](docs/adr/0038-mcp-server-plugin.md), [0039](docs/adr/0039-axum-for-the-mcp-http-server.md), [0040](docs/adr/0040-mcp-stdio-bridge.md), [0041](docs/adr/0041-file-actions-for-service-plugins.md) |
| Wall art | Walls carry a wall texture (`style` hash) and are drawn with it as strips with path geometry, cut at doors, above objects and below Overhead, in editor and bake; as thick as the texture is high unless the wall sets its own `thickness`. | [0042](docs/adr/0042-wall-art.md), [0048](docs/adr/0048-wall-thickness.md) |
| Layers | Free layers per level hold objects and floor fills, drawn in order (Floor layers at the bottom are ground; wall art below the first Overhead/GM layer); roles instead of restrictions. | [0043](docs/adr/0043-layer-system.md) |
| Foundry Scene Levels | Exporters may ask for split bakes (`Exporter::split_overhead`): background below the first Overhead/GM layer, foreground above; the lowest level on each side of the ground is opaque, the others see-through. A level looks down only on the levels below it on its side of the ground (`levels::looks_down_on`), in the editor and as Foundry `visibility`; what is drawn on a level above another becomes a Define Surface region with movement-only walls at its edges; `initialLevel`, stairs across both bands; data marked `_stats.coreVersion`. | [0044](docs/adr/0044-foundry-scene-levels-in-full.md), [0052](docs/adr/0052-looking-down-and-standing-on-upper-levels.md) |
| Levels below | Upper levels show the levels below them in the editor: baked on the CPU in the background (`bake_below`) and drawn as an underlay (`ViewportFrame::underlay`); toggle *Levels below*. | [0046](docs/adr/0046-levels-below-as-a-baked-underlay.md) |
| Breaking objects | Objects may carry a `clip` polygon (image coordinates); the Break tool / `break_object` replace an object with seeded, jagged pieces (i_overlay slicing), one undo step. | [0047](docs/adr/0047-broken-objects-as-clipped-pieces.md) |
| Assets in maps | Never bundled; hash + pack id/version references; graceful missing-asset handling. | [0008](docs/adr/0008-no-asset-bundling.md) |
| Pack reading wishes | Pack authors' flags (e.g. "don't read in 3rd-party tools") are shown in one confirmation dialog listing the packs, never enforced. | [0031](docs/adr/0031-pack-reading-wishes-are-informational.md) |
| Asset store | Packs indexed **in place** (no copying): SQLite index (`rusqlite`, bundled) of content hashes, sizes, names, tags and locations; `image` for decoding; `AssetLibrary` port, `SqliteAssetLibrary` adapter. Tests use synthetic packs only. | [0009](docs/adr/0009-content-addressed-asset-store.md), [0023](docs/adr/0023-asset-store-indexes-packs-in-place.md), [0024](docs/adr/0024-rusqlite-for-the-asset-index.md), [0025](docs/adr/0025-image-for-decoding-assets.md) |
| Testing | Layered strategy; benchmarks report on PRs, gate on `develop`/`main`; parser fuzzing after v0.1, before the first public release. | [0010](docs/adr/0010-testing-strategy.md), [0035](docs/adr/0035-parser-fuzzing-after-v0-1.md) |
| Arch rules | Written in ADL (`docs/architecture/*.adl`); each ADL has exactly one cargo-pup rules file `xtask/src/rules/<name>.rs` and vice versa, one named lint per `ASSERT`. pup runs like Clippy. | [0011](docs/adr/0011-architecture-rules-as-adl.md), [0017](docs/adr/0017-architecture-checks-with-cargo-pup.md) |
| Dependencies | Frameworks: stable 1.x + broad use. Pre-1.0 de-facto-standard libraries allowed with one ADR each. No WebView. Enforced by `cargo-deny` (`deny.toml`). | [0018](docs/adr/0018-dependency-policy.md) |
| Branching | Gitflow: `main`, `develop`, `feature/*`, `release/*`, `hotfix/*`. | [0012](docs/adr/0012-gitflow-branching.md) |
| Licensing | App GPL-3.0-or-later; `sloth-format`, `mapsloth-plugin-api` and the format spec MIT; mods (v0.4) build against an MIT WIT interface; Slint under GPL in public builds (royalty-free kept possible for a closed build); dependencies permissive only; packages ship `THIRD-PARTY-LICENSES.html` (`cargo-about`); outside contributions need a CLA. | [0057](docs/adr/0057-licensing.md) |
| Scope | MVP = performance + core authoring + Foundry/UVTT export; Linux + Windows; open source. | [0013](docs/adr/0013-mvp-scope-and-platforms.md) |

## Commands
- `cargo run --release -p mapsloth-app [map.slothmap]`: run the app. `MAPSLOTH_DATA_DIR=<dir>` uses another data directory (default `~/.local/share/mapsloth`: asset library in `assets/`, autosave copies in `recovery/`); `MAPSLOTH_ASSETS_DIR=<dir>` only another asset library. Settings live in `~/.config/mapsloth/settings.json` (`MAPSLOTH_CONFIG_DIR` overrides).
- `mapsloth-app --mcp-stdio`: MCP over stdin/stdout, forwarded to the running app's MCP server (for stdio-only clients).
- `cargo run --release -p mapsloth-adapter-assets --example import -- <library dir> <packs…>`: import packs from the command line.
- `cargo xtask check`: fmt, clippy (all targets), tests, then architecture lints. Run before pushing. `cargo xtask check --full` adds what else CI runs: `pup --fixture` and `cargo deny check`.
- `cargo xtask pup`: regenerate `pup.ron` and run cargo-pup; `cargo xtask pup --fixture`: prove every lint fires.
- `cargo xtask gen`: regenerate `pup.ron` after changing rules.
- `cargo deny check`: dependency policy.
- cargo-pup needs `rustup toolchain install nightly-2026-01-22 --component rust-src,rustc-dev,llvm-tools-preview` and `cargo +nightly-2026-01-22 install cargo_pup --locked` (see CONTRIBUTING.md). Product builds stay on stable.

## Working rules
- Follow clean code and the hexagonal dependency rule. Domain and application crates must not depend on the UI toolkit, OpenGL, SQLite, `sloth-format` or any adapter.
- Coordinates are grid-unit floats; pixels exist only in `mapsloth-render`, the CPU bake (`application::bake`) and the exporters, the `Viewport` port's frame, the plugin API's pointer input and pick distances, and asset images (ADR-0054).
- An architecturally relevant change needs a new ADR in `docs/adr/` and an entry in its index. Never edit an accepted ADR's content; supersede it.
- Writing or changing an ADL file (`docs/architecture/*.adl`) means writing or updating its rules file `xtask/src/rules/<name>.rs` in the same change: one named lint per `ASSERT` via `Rules::assert`/`assert_each` with the `ASSERT` line quoted verbatim, the ADL SHA-256 in the header, then `cargo xtask gen` to refresh `pup.ron`. Every lint must also fire on `xtask/fixtures/violating` (extend the fixture). Never commit an ADL without its rules file or vice versa.
- Every new pre-1.0 dependency needs its own ADR (ADR-0018).
- Work on `feature/*` branches from `develop`; never commit directly to `main` or `develop`. Use Conventional Commits.
- Spikes and prototypes stay on their feature branch forever. Decisions and docs derived from them go to `develop` on a separate docs/feature branch, linking to the spike branch on GitHub.
- Repository: https://github.com/codeStev/mapSloth (public). License: GPL-3.0-or-later for the app; MIT for `sloth-format`, `mapsloth-plugin-api` and the format spec (ADR-0057). Dependencies must stay permissive (`deny.toml`, `about.toml`).
- Test only with synthetic asset packs, never purchased ones.
