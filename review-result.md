# Code and architecture review (2026-11-13)

Scope: the whole workspace on `develop` at `1d7b39c`, checked against the ADRs
(`docs/adr`), the architecture rules (`docs/architecture/*.adl`, cargo-pup,
cargo-deny), the testing strategy (`docs/testing-strategy.md`, ADR-0010) and
clean-code expectations. Fixes live on `feature/review-cleanup`, one commit per
finding; this file records every finding and whether it was solved.

The review ran in two passes. The first compared documents, rules and code
structure (sections A–D). The second read the code paths where a mistake costs
the user work or crashes the app: undo and transactions, file I/O, parsers of
foreign files, the MCP service, worker threads (section E), and closed several
findings the first pass had left open.

**Totals:** 45 findings: 36 solved, 1 solved in part, 0 open, 8 observations
that need no action. The second branch, `feature/review-followups`, took on
everything the first had left open. What remains of the partly solved ones:
migration tests once a second schema version exists (C3). The asset sidebar
became its own Slint components later (B8), and the UI's panel rows and drop
targets got tests (C6).

Legend: ✅ solved on the branch · 🔲 open (needs the owner's decision or a
larger change) · ℹ️ observation, no action needed.

## Baseline

| Gate | Result on `develop` |
|---|---|
| `cargo fmt --all --check` | clean |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo test --workspace` | all green (one test ignored by design: real packs, local only) |
| `cargo xtask pup` (28 lints) | clean |
| `cargo xtask pup --fixture` | all 28 lints fire |
| `cargo deny check` | passes, with one `unused-wrapper` warning (see A3) |
| ADL ↔ rules traceability tests | pass |

The automated gates were already green. Everything below came out of reading
the code and the documents against each other.

## A. Architecture and ADR compliance

| # | Finding | Status |
|---|---|---|
| A1 | **Test fakes violate `naming.adl`.** `naming.adl` asserts that every implementor of `SceneRepository` / `AssetLibrary` carries the trait name. The test doubles `Library` (MCP tests, Dungeondraft import tests), `Repository` (MCP tests), `Discard` (autosave tests) and `MemoryRepository` (document tests) did not. cargo-pup never sees them because it lints non-test code only, so the rule was silently bypassed in tests. Renamed to `OneAssetLibrary`, `MemorySceneRepository`, `DiscardSceneRepository`. | ✅ `288b7af` |
| A2 | **`image`, `rfd` and the MCP stack had no architecture rule.** ADR-0022 (rfd), ADR-0025 (image "in adapters only") and ADR-0038/0039 (rmcp, tokio, axum in `mapsloth-mcp`) are decisions without a lint. `external-libraries.adl` now has three more `ASSERT`s, each with its cargo-pup lint and a violation in the fixture (31 lints fire). | ✅ `ca0b5a5` |
| A3 | **`deny.toml` was stale and incomplete.** `slint` listed `mapsloth-app` as a wrapper that no longer depends on it (the `unused-wrapper` warning); the composition-root-only list ("adapters are wired only by the composition root") missed three adapters: `mapsloth-export-image`, `mapsloth-import-dungeondraft`, `mapsloth-tools`. Added those plus `rfd`, `rmcp`, `axum`, `schemars` wrappers. `image` cannot be banned at Cargo level because Slint depends on it; the new ADL rule covers it (same approach as `glow`). | ✅ `b776bbb` |
| A4 | **Pixel rule is stated wrongly in three places.** ADR-0002, `overview.md` and `CLAUDE.md` say "pixels only in `mapsloth-render` and exporters", but ADR-0027 deliberately puts the CPU bake with `pixels_per_cell` into `mapsloth-application::bake`, the `Viewport` port carries `rect_px`, and the plugin API converts a pixel reach via zoom. `overview.md` and `CLAUDE.md` now name the exceptions and cite ADR-0027. ADR-0002 is accepted and therefore untouched; if the owner wants the rule itself restated, that is a superseding ADR. | ✅ docs `597eb95`; ADR-0054 amends ADR-0002 (accepted with the owner on 2026-11-13) |
| A5 | **Serialization rule is stated wrongly.** ADR-0020 ("only `sloth-format` and `mapsloth-adapter-file` use serde") was amended by ADR-0038 for `mapsloth-mcp`, but `mapsloth-adapter-assets` (Dungeondraft pack metadata), the three exporters and the Dungeondraft importer also use `serde`/`serde_json` without any ADR mentioning it. The code matches the ADL (core free of serde; adapters may use it) and that is the sensible rule, so `CLAUDE.md` now states it that way. | ✅ `597eb95`; ADR-0053 (`e4495fe`), accepted by the owner on 2026-11-13 |
| A6 | **MCP dependencies declared outside the workspace manifest.** `rmcp`, `tokio`, `axum`, `schemars` were the only libraries pinned in a crate manifest instead of `[workspace.dependencies]` with an ADR comment like every other dependency. Moved. | ✅ `b776bbb` |
| A7 | **Eight ADRs are still `Proposed` although long implemented and shipped**: 0026 (fills), 0027 (bake/exporters), 0028 (terrain), 0029 (autosave), 0030 (paths), 0033 (portals between levels), 0034 (prefabs), 0037 (release packaging). `CLAUDE.md` carries "(proposed)" markers for them. ADR-0001 defines `Proposed → Accepted`; accepting is the owner's call (as done for 0052 in `c82cd22`). | ✅ accepted by the owner on 2026-11-13 (status lines, ADR index and `CLAUDE.md` updated) |
| A8 | `hexagonal.adl` classes `mapsloth_tools` as an **Adapter**, `external-libraries.adl` as **Core**. Both are intended (tools are pure, but they sit outside the application like adapters) and the lints are consistent; the terminology is not. `overview.md` now says so. | ✅ `aee1399` |
| A9 | `Services` (the container of all ports) is defined in the UI adapter `mapsloth-ui-slint`, filled by `mapsloth-app`. The composition root still does the wiring, so the rule of ADR-0002 holds; the type living in an adapter is a pragmatic choice because the UI owns the event loop. | ℹ️ |
| A10 | `FlowDto` is the only DTO in `sloth-format` without `#[serde(flatten)] extra`, so unknown keys inside `fluids[].flow` are dropped on round trip, contrary to ADR-0020's "every DTO keeps unknown fields". `FlowDto` has `extra` now and the domain's `Flow` an `Opaque` (it is no longer `Copy`); the round-trip test covers it. | ✅ `a44f963` |
| A11 | The plugin API's `Documents` and `Service::start`, and the `Viewport::init` port, return `Result<_, String>`. Stringly typed errors in a published API are hard to match on; the rest of the ports use proper error enums (`RepositoryError`, `AssetError`, `ExportError`). Changing it is an API change; do it before the plugin API freezes (v0.4). **Follow-up:** `DocumentError`, `ServiceError` (`InUse` for a taken port) and `ViewportError`, all `#[non_exhaustive]`; `Documents::new_map` can't fail and returns nothing. | ✅ `8b63f14` (follow-up branch) |
| A12 | **`naming.adl` covered two of the five storage ports.** `RecoveryStore`, `PrefabStore` and `SettingsStore` had no naming rule; the adapters happened to conform, the test fakes (`Memory`, `Prefabs`) did not. Three more `ASSERT`s with lints and fixture violations (34 lints fire). `AssetImages`, `AssetLookup`, `Viewport` and `IdGenerator` stay without a rule: their implementors are deliberately named for what they are (`AssetImageDecoder`, `NoAssets`, `GlViewport`). | ✅ `a748495` |

## B. Clean code

| # | Finding | Status |
|---|---|---|
| B1 | **`mapsloth-mcp/src/tools.rs` was 4105 lines**: one `impl` with 50 tool methods, all helpers, all parameter structs and 1600 lines of tests. Split into `tools/{map,objects,elements,ground,layout,assets,files}.rs`, each with its own `tool_router` (rmcp's router combination), shared helpers in `tools/mod.rs`, tests in `tools/tests.rs`. No tool changed; the tool list test still passes. | ✅ `513cc34` |
| B2 | **`mapsloth-domain/src/command.rs` was 1955 lines** holding 42 commands. Now `command/{objects,fills,walls,lights,notes,terrain,layers,paths,map,portals,levels,composite}.rs` with the trait and `CommandError` in `mod.rs`, all re-exported so `mapsloth_domain::command::AddWallCommand` is unchanged. | ✅ `997345a` |
| B3 | **Duplicated geometry.** `walls.rs` and `paths.rs` each had a private `distance()`, and 25 more places spelled out `(a.x - b.x).hypot(a.y - b.y)`. `Point::distance` in the domain replaces all of them. | ✅ `1e6c2aa` |
| B4 | Redundant `[dev-dependencies]` that repeat normal dependencies (`zip` in `sloth-format`; `image`, `sha2` in `mapsloth-adapter-assets`). Removed. | ✅ `b776bbb` |
| B5 | `CLAUDE.md` and the xtask doc described `cargo xtask check` as running a build step; it runs fmt, clippy (all targets), tests and pup. Docs corrected. `cargo deny check` and `pup --fixture` are CI-only; `cargo xtask check --full` now runs both after `check`. | ✅ `597eb95`, `6ff8562` |
| B6 | `mapsloth-render/src/gl.rs` (1547 lines) has 50 `unsafe` blocks and 5 `// SAFETY:` comments; `lib.rs` documents the context contract once and refers back to it. Acceptable for a GL adapter, but each `unsafe` block should state why it is sound. **Follow-up:** every `unsafe` block has a `// SAFETY:` comment, enforced by `clippy::undocumented_unsafe_blocks` for the workspace. Writing them showed that three texture uploads (terrain weights, liquid mask, levels-below image) trusted their callers on the data length, while GL reads width × height × depth texels from the pointer whatever the slice's length; they check it now. | ✅ `b02c35d` |
| B7 | `mapsloth-application/src/bake.rs` (1717 lines; 1000 production) and `mapsloth-export-foundry/src/lib.rs` (1094) are the next-largest files. Both are cohesive. The bake's tests moved to `bake/tests.rs` (`bake.rs` is 1003 lines now); `export-foundry` is unchanged. **Follow-up:** the Foundry exporter is `lib.rs` (exporter), `scene.rs` (document from level, grid and light parts), `walls.rs`, `regions.rs`, `tests.rs`; the golden file shows the output unchanged. | ✅ `b278d62` (bake), `121e480` (foundry) |
| B8 | `mapsloth-ui-slint/ui/main.slint` is one 1445-line file. Slint supports components in separate files; the tool panel and the asset browser are natural cuts. **Follow-up:** structs in `types.slint`, small widgets in `widgets.slint`, the tool panel as `ToolPanel` in `tool-panel.slint` (1445 → 1154 lines). **Second follow-up:** the asset browser as `AssetBrowser` in `asset-browser.slint` and the colour palette with its wheel as `ColorPalette` in `palette.slint`, slotted into the browser; the window keeps its properties, so the Rust side is unchanged (1154 → 1121 lines; the browser and palette blocks, 167 lines, now live in their own files). Screenshots before and after are pixel-identical. | ✅ `175f90f`, asset browser on `feature/asset-sidebar-component` |
| B9 | `Mutex::lock().unwrap()` in `application::images` and the UI's asset worker: a panicking worker would poison the mutex and take the UI down with it. Looked at again in the second pass: the locks are only held around queue pushes and pops, so poisoning is not the risk. The risk was the decode itself, see E4. | ✅ via E4 |
| B10 | Test helpers `normalize(Value)` exist twice (`sloth-format/tests`, `mapsloth-adapter-file/tests`). **Follow-up:** both, and the fixture map the adapter's tests read from `sloth-format/tests` by relative path, come from `sloth_format::testing` (feature `test-support`, like `mapsloth_application::testing`); `deny.toml` lets `sloth-format`'s own tests depend on it. | ✅ on `feature/shared-format-test-support` |
| B12 | **Long functions.** Over 150 lines: `ui-slint/edit.rs::connect` (322), `adapter-file/mapping.rs::flat_to_domain` (241) and `flat_to_document` (222), `ui-slint/layers.rs::connect` (230), `export-foundry::foundry` (195), `render::render` (186), `ui-slint/hosted.rs::connect` (172), `import-dungeondraft::convert` (165). The `connect` functions are lists of callback registrations and the mappers one block per element type, so each splits along obvious lines; none of it was done here because the UI ones cannot be checked without clicking through the app. **Follow-up:** mappers split per element type, `convert` and `render` into named steps (`terrain_slots` gained a test), the UI `connect` functions into callback groups. No function in the workspace is over 150 lines; the longest are `tools::select::drag` (143) and `hosted::widget_row` (136). | ✅ `fb8c4a6`, `380d032`, `46c44eb`, `5ca06a8` |
| B13 | `Document::object_layer` reports a map without an object layer as `CommandError::UnknownLayer(LayerId(0))`, an id that names no layer. A variant of its own would say what happened. | ℹ️ |
| B11 | No `TODO`/`FIXME`, no `unimplemented!` outside test fakes, no `allow(...)` except on the generated Slint module, `missing_docs` satisfied everywhere. | ℹ️ good |

## C. Testing strategy (ADR-0010)

| # | Finding | Status |
|---|---|---|
| C1 | **Domain property tests missing.** The strategy's Domain row promises proptest `invert(apply(s)) == s` for every command; the only proptest lived in `mapsloth-application::editor` (place/remove/move sequences) and `mapsloth-domain` had no `proptest` dev-dependency. Added `command/proptests.rs`: random place/remove/transform/recolour, wall and light commands on a fixture scene; the inverse restores the start, its inverse redoes the end, failing commands change nothing. | ✅ `d10a958` |
| C2 | Shared **adapter contract suites** per port (file vs. in-memory `SceneRepository`) do not exist; the strategy already marks this *partly planned*. Now there is one contract per storage port in `mapsloth_application::testing` (feature `test-support`): `scene_repository_contract`, `recovery_store_contract`, `prefab_store_contract`, each run against the file adapter and the in-memory fake. The three hand-written copies of those fakes (autosave, Stamp tool and MCP tests) are replaced by the shared ones. `AssetLibrary` has no contract yet. **Follow-up:** `asset_library_contract` (a folder of images: import, idempotent re-import, search/count/paging, find with another extension, read back) runs against `SqliteAssetLibrary`. It showed the port's doc was wrong: searches with words are ranked by relevance, not by name. | ✅ `820d6ea`, `7719e14` |
| C3 | **Format**: round-trip tests exist; "migration tests from archived fixtures of every past `schemaVersion`" cannot exist yet (only 1.0.0). Property tests on arbitrary maps are missing. **Follow-up:** a property test saves and loads arbitrary maps (objects, walls, doors, lights, fills). It found a real bug: `serde_json` parses floats approximately without its `float_roundtrip` feature, so coordinates could change in their last bit on every load; fixed. Migration fixtures wait for a second schema version. | ✅ in part `0721434`; 🔲 migrations |
| C4 | **Export**: unit tests on the JSON exist (Foundry 11, UVTT 7, PNG 1); golden files are planned. **Follow-up:** golden files of the whole Foundry and UVTT documents, compared by `testing::assert_golden`; `MAPSLOTH_BLESS=1` rewrites them; LF on every platform. | ✅ `fa3171b` |
| C5 | **MCP**: 28 tests for 50 tools, driven through a fake host. The tool-list test guards the router, but roughly half the tools have no direct test (edit_* family, layers, prefabs, files). **Follow-up:** the count was wrong: only `delete_objects`, `recolor_objects` and `redo` had no direct test. They have one now; all 50 tools are tested. | ✅ `1430ba2` |
| C6 | **UI**: 3 tests in 5354 lines. "Thin by design" holds for routing, but `hosted.rs` (1076 lines: widget rows, overlay path building, drop targets) is logic that could be tested without a window. **Follow-up:** the overlay's screen paths (lines, rects, circles, dots, guides) are tested without a window. `widget_row` and `drop_target` need the window's state. **Second follow-up:** `widget_row` gets thumbnails, names and pictures through a small `RowImages` trait (the state; a fake in tests), the drop hit-test is the window-free `drop_spot`, and typed numbers go through `typed_value`; tests cover every widget kind's row, thumbnails still decoding, number formatting and typed values (scale, decimal comma, bounds), and where drops land (entries, whole widgets, padding, none). | ✅ `0c5d0ca`, panel rows and drops on `feature/ui-panel-tests` |
| C7 | The ignored test in `mapsloth-adapter-assets` runs against real packs from `PACKS_DIR` by hand. It is opt-in and never runs in CI, but sits next to the rule "test only with synthetic packs". Keep it documented as a local smoke test, or move it to an example. | ℹ️ |
| C8 | Tests per crate at the end of the branch: application 145, tools 59, domain 40 (plus the property tests), mcp 28, adapter-file 24, adapter-assets 22, render 21, import 12, foundry 11, format 10, uvtt 7, plugin-api 5, ui 3, image export 1, app 0 (composition root). | ℹ️ |

## D. Dependencies and tooling

| # | Finding | Status |
|---|---|---|
| D1 | `cargo deny check` reports 26 crates with duplicate versions, all from the Slint/winit tree. Informational (`multiple-versions = "warn"`). | ℹ️ |
| D2 | cargo-pup 0.1.9 and cargo-deny are installed but `~/.cargo/bin` is not on the default PATH of a non-login shell; `cargo xtask check` fails at the pup step without it. `CONTRIBUTING.md` says so now. | ✅ `6ff8562` |

## E. Robustness (second pass)

Production code is free of `unwrap`/`expect`/`panic!` apart from two
"cannot happen" spots and mutex locks, so the findings here are about
foreign input and about two actors editing at once.

| # | Finding | Status |
|---|---|---|
| E1 | **A service call could swallow or undo the user's drag.** MCP tools run on the main thread between frames (`ui-slint/services.rs`). If one arrived while a tool had a transaction open (dragging a light, painting terrain, typing in a panel), the tool's `begin_transaction` did nothing, and its `finish` either committed the user's half-done drag into the MCP undo step or, when the MCP call failed, rolled the drag back. Undo and pan already called `hosted::settle` first; service jobs now do too. Not covered by a test: it needs a window (see C6). | ✅ `c36c2ba` |
| E2 | **A damaged `.dungeondraft_pack` could abort the app.** `pck::read_entries` reserved memory for the file count and each name length as read from the file (up to 4 billion entries, 4 GiB names), and `Location::read` allocated an asset's announced size (a `u64`) before reading. All three are now checked against the file's length and reported as errors. Three tests with crafted tables, one for the location. | ✅ `66acc68` |
| E3 | **`map.json` was unpacked without a limit.** A small `.slothmap` can unpack to any size (zip bomb). Reading stops at 4 GiB (`MAX_MANIFEST_BYTES`, about six times the largest possible terrain) with `FormatError::TooLarge`. This is an implementation limit, not part of the format; `TTRPG_FORMAT_SPEC.md` is unchanged. Parser fuzzing stays planned (ADR-0035). | ✅ `7f58042` |
| E4 | **A panic in the image decoder left images pending forever.** `ImageCache` workers called `AssetImages::decode` unguarded. Pack images are foreign input; a panic there ended the worker thread, the image stayed "pending", and after as many bad images as workers nothing decoded any more. The panic is now caught at the worker boundary and becomes a failed image; `AssetImageDecoder` no longer fails every later decode over a poisoned index lock. Test with a panicking fake. | ✅ `1ee6865` |
| E5 | `settings.json` and the recovery copies' `<key>.json` were written in place, so a crash mid-write left a cut-off file (the map files already used temp file + rename). Both go through the same pattern now. | ✅ `1ec0e19` |
| E6 | **The stdio bridge may run a tool twice.** `bridge::forward` retries a call once after any error. If the connection broke after the app ran the tool but before the answer arrived, a second `place_object` places a second object. Retrying only when the connection was already closed before sending would be safe; telling the cases apart needs a closer look at rmcp's error types. Also, the bridge answers every failure with "MapSloth is not reachable", hiding the real error. **Follow-up:** sent again only when sending failed (`TransportSend`: e.g. the app restarted and doesn't know the session); protocol errors pass through; "not reachable" and "no answer, it may have run" are told apart. Tested against a real server that restarts. | ✅ `b5689e7` |
| E7 | A host job that arrives while the UI state is borrowed (a nested event loop, e.g. during a native file dialog) is dropped, and the caller is told "MapSloth is closing". Safe, but the message is wrong; "busy, try again" would be right. **Follow-up:** the job retries every 50 ms until the state is free. | ✅ `2988a53` |
| E8 | `image::load_from_memory` decodes with the `image` crate's default limits; a huge image in a pack is decoded in full before it is scaled down. `image::ImageReader` with `Limits` would cap it. **Follow-up:** the `image` crate does apply a 512 MiB allocation limit by default, but some decoders ignore it; decoding now refuses images over 16384 px a side from their header (the largest asset in the real library is 10240 px). | ✅ `984e458` |
| E9 | `SceneEditor::undo`/`redo` work while a transaction is open and would then take steps out of it. Every caller in the UI settles first (E1), so it cannot happen today; the editor itself does not prevent it. | ℹ️ |
| E10 | The asset index builds its SQL with bound parameters throughout; search words are quoted for FTS5. Recovery and prefab keys are checked to be hex before they become file names. The MCP server binds to 127.0.0.1 only and rmcp checks the `Host` header. Nothing to do. **Note (2026-11-30):** this is deliberate and also means clients on another machine can't reach the MCP directly (an SSH tunnel to `127.0.0.1:7350` works), and the app needs a display (a virtual one on a server) because MCP calls run on the UI's main thread. Remote MCP and a headless mode are open questions on the roadmap (*After the MVP*), each needing an ADR first. | ℹ️ good |

## Verification on the branch

On `feature/review-cleanup`, `cargo xtask check --full` passes: fmt, clippy on
all targets, 393 workspace tests (one ignored by design, C7), 34 pup lints on
the workspace, all 34 firing on the violating fixture, and `cargo deny check`
(advisories, bans, licenses, sources; only the informational duplicate-version
notes of D1).

Not verified: E1 and the rest of the UI were not exercised in the running
app; the change is one call that undo already makes at the same point.

On `feature/review-followups`, `cargo xtask check --full` passes as well:
405 workspace tests (one ignored by design), 34 pup lints on the workspace
and the fixture, `cargo deny check`. The UI and renderer changes were checked
in the running app (headless KWin session, a copy of a real map, the real
asset library): the map renders as before; the Terrain tool's panel (slot
pick, slider, folding) and the Stamp tool's text field and buttons work.

## Commits on `feature/review-cleanup`

1. `288b7af` test: name test fakes after the ports they implement
2. `1e6c2aa` refactor(domain): Point::distance replaces the duplicated distance helpers
3. `b776bbb` build: tighten the dependency policy, declare the MCP stack in the workspace
4. `ca0b5a5` docs(architecture): image, rfd and the MCP stack stay in their adapters
5. `597eb95` docs: align the pixel and serialization rules with ADR-0027 and ADR-0038
6. `db601ea` style: rustfmt after the distance refactor
7. `513cc34` refactor(mcp): split the 4100-line tools file into one module per area
8. `997345a` refactor(domain): one command module per concern
9. `d10a958` test(domain): property test that every command's inverse restores the scene
10. `9c326a4` docs: review findings and what the cleanup branch solved
11. `c36c2ba` fix(ui): finish the user's open edit before a service job runs
12. `66acc68` fix(assets): sizes from a pack's file table never drive allocations unchecked
13. `7f58042` fix(format): stop reading a map.json that unpacks beyond 4 GiB
14. `1ee6865` fix(application): a panicking image decoder fails one image, not its worker
15. `a44f963` fix(format): unknown fields inside a fluid's flow survive a round trip
16. `b278d62` refactor(application): the bake's tests live in their own file
17. `820d6ea` test: one contract per storage port, run against the file adapters and the fakes
18. `a748495` docs(architecture): implementors of the store ports are named after them
19. `6ff8562` build(xtask): check --full runs everything CI runs
20. `e4495fe` docs(adr): propose 0053, serde in adapters for their own formats
21. `aee1399` docs: contract suites, check --full and the two roles of mapsloth-tools
22. `1ec0e19` fix(file): settings and recovery metadata are replaced atomically

## Commits on `feature/review-followups`

1. `b5689e7` fix(mcp): the stdio bridge never runs a tool call twice
2. `2988a53` fix(ui): a service job that finds the app busy waits instead of failing
3. `984e458` fix(assets): asset images over 16384 px a side are refused from their header
4. `8b63f14` refactor(plugin-api)!: typed errors instead of strings in the public API
5. `7719e14` test: AssetLibrary contract on a folder of images, run against SQLite
6. `1430ba2` test(mcp): recolour, delete and redo through the MCP tools
7. `fa3171b` test(export): golden files of the whole Foundry and UVTT documents
8. `0721434` fix(format): numbers in map.json are read back exactly
9. `0c5d0ca` test(ui): the overlay's screen paths, without a window
10. `b02c35d` refactor(render): every unsafe block says why it is sound
11. `fb8c4a6` refactor(file): one mapping function per element type
12. `121e480` refactor(export-foundry): the scene document, walls and regions in modules of their own
13. `380d032` refactor(import-dungeondraft): convert reads as the steps it takes
14. `46c44eb` refactor(render): render streams textures, uploads the scene and places terrain slots in parts
15. `5ca06a8` refactor(ui): connect functions register their callbacks in named groups
16. `175f90f` refactor(ui): main.slint's data types, small widgets and the tool panel in files of their own
