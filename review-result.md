# Code and architecture review (2026-11-13)

Scope: the whole workspace on `develop` at `1d7b39c`, checked against the ADRs
(`docs/adr`), the architecture rules (`docs/architecture/*.adl`, cargo-pup,
cargo-deny), the testing strategy (`docs/testing-strategy.md`, ADR-0010) and
clean-code expectations. Fixes live on `feature/review-cleanup`, one commit per
finding; this file records every finding and whether it was solved.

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
| A4 | **Pixel rule is stated wrongly in three places.** ADR-0002, `overview.md` and `CLAUDE.md` say "pixels only in `mapsloth-render` and exporters", but ADR-0027 deliberately puts the CPU bake with `pixels_per_cell` into `mapsloth-application::bake`, the `Viewport` port carries `rect_px`, and the plugin API converts a pixel reach via zoom. `overview.md` and `CLAUDE.md` now name the exceptions and cite ADR-0027. ADR-0002 is accepted and therefore untouched; if the owner wants the rule itself restated, that is a superseding ADR. | ✅ docs `597eb95`; 🔲 ADR-0002 wording |
| A5 | **Serialization rule is stated wrongly.** ADR-0020 ("only `sloth-format` and `mapsloth-adapter-file` use serde") was amended by ADR-0038 for `mapsloth-mcp`, but `mapsloth-adapter-assets` (Dungeondraft pack metadata), the three exporters and the Dungeondraft importer also use `serde`/`serde_json` without any ADR mentioning it. The code matches the ADL (core free of serde; adapters may use it) and that is the sensible rule, so `CLAUDE.md` now states it that way. | ✅ `597eb95`; 🔲 consider a one-line amending ADR so 0020's text is not the only record |
| A6 | **MCP dependencies declared outside the workspace manifest.** `rmcp`, `tokio`, `axum`, `schemars` were the only libraries pinned in a crate manifest instead of `[workspace.dependencies]` with an ADR comment like every other dependency. Moved. | ✅ `b776bbb` |
| A7 | **Eight ADRs are still `Proposed` although long implemented and shipped**: 0026 (fills), 0027 (bake/exporters), 0028 (terrain), 0029 (autosave), 0030 (paths), 0033 (portals between levels), 0034 (prefabs), 0037 (release packaging). `CLAUDE.md` carries "(proposed)" markers for them. ADR-0001 defines `Proposed → Accepted`; accepting is the owner's call (as done for 0052 in `c82cd22`). | 🔲 owner decision |
| A8 | `hexagonal.adl` classes `mapsloth_tools` as an **Adapter**, `external-libraries.adl` as **Core**. Both are intended (tools are pure, but they sit outside the application like adapters) and the lints are consistent; the terminology is not. Worth one sentence in `overview.md` when the ADLs are next touched. | ℹ️ |
| A9 | `Services` (the container of all ports) is defined in the UI adapter `mapsloth-ui-slint`, filled by `mapsloth-app`. The composition root still does the wiring, so the rule of ADR-0002 holds; the type living in an adapter is a pragmatic choice because the UI owns the event loop. | ℹ️ |
| A10 | `FlowDto` is the only DTO in `sloth-format` without `#[serde(flatten)] extra`, so unknown keys inside `fluids[].flow` are dropped on round trip, contrary to ADR-0020's "every DTO keeps unknown fields". Fixing it needs an `Opaque` on the domain's flow as well. | 🔲 small, format-touching |
| A11 | The plugin API's `Documents` and `Service::start`, and the `Viewport::init` port, return `Result<_, String>`. Stringly typed errors in a published API are hard to match on; the rest of the ports use proper error enums (`RepositoryError`, `AssetError`, `ExportError`). Changing it is an API change; do it before the plugin API freezes (v0.4). | 🔲 |

## B. Clean code

| # | Finding | Status |
|---|---|---|
| B1 | **`mapsloth-mcp/src/tools.rs` was 4105 lines**: one `impl` with 50 tool methods, all helpers, all parameter structs and 1600 lines of tests. Split into `tools/{map,objects,elements,ground,layout,assets,files}.rs`, each with its own `tool_router` (rmcp's router combination), shared helpers in `tools/mod.rs`, tests in `tools/tests.rs`. No tool changed; the tool list test still passes. | ✅ `513cc34` |
| B2 | **`mapsloth-domain/src/command.rs` was 1955 lines** holding 42 commands. Now `command/{objects,fills,walls,lights,notes,terrain,layers,paths,map,portals,levels,composite}.rs` with the trait and `CommandError` in `mod.rs`, all re-exported so `mapsloth_domain::command::AddWallCommand` is unchanged. | ✅ `997345a` |
| B3 | **Duplicated geometry.** `walls.rs` and `paths.rs` each had a private `distance()`, and 25 more places spelled out `(a.x - b.x).hypot(a.y - b.y)`. `Point::distance` in the domain replaces all of them. | ✅ `1e6c2aa` |
| B4 | Redundant `[dev-dependencies]` that repeat normal dependencies (`zip` in `sloth-format`; `image`, `sha2` in `mapsloth-adapter-assets`). Removed. | ✅ `b776bbb` |
| B5 | `CLAUDE.md` and the xtask doc described `cargo xtask check` as running a build step; it runs fmt, clippy (all targets), tests and pup. Docs corrected. `cargo deny check` and `pup --fixture` are CI-only; running them from `check` when the tools are installed would make the local gate match CI. | ✅ docs `597eb95`; 🔲 extend `check` |
| B6 | `mapsloth-render/src/gl.rs` (1547 lines) has 50 `unsafe` blocks and 5 `// SAFETY:` comments; `lib.rs` documents the context contract once and refers back to it. Acceptable for a GL adapter, but each `unsafe` block should state why it is sound. | 🔲 |
| B7 | `mapsloth-application/src/bake.rs` (1717 lines; 1000 production) and `mapsloth-export-foundry/src/lib.rs` (1094) are the next-largest files. Both are cohesive; moving the tests out of `bake.rs` would be the cheap first step. | 🔲 |
| B8 | `mapsloth-ui-slint/ui/main.slint` is one 1445-line file. Slint supports components in separate files; the tool panel and the asset browser are natural cuts. | 🔲 |
| B9 | `Mutex::lock().unwrap()` in `application::images` and the UI's asset worker: a panicking worker would poison the mutex and take the UI down with it. Low risk in practice; `lock().unwrap_or_else(PoisonError::into_inner)` would be more forgiving. | ℹ️ |
| B10 | Test helpers `normalize(Value)` exist twice (`sloth-format/tests`, `mapsloth-adapter-file/tests`). | ℹ️ |
| B11 | No `TODO`/`FIXME`, no `unimplemented!` outside test fakes, no `allow(...)` except on the generated Slint module, `missing_docs` satisfied everywhere. | ℹ️ good |

## C. Testing strategy (ADR-0010)

| # | Finding | Status |
|---|---|---|
| C1 | **Domain property tests missing.** The strategy's Domain row promises proptest `invert(apply(s)) == s` for every command; the only proptest lived in `mapsloth-application::editor` (place/remove/move sequences) and `mapsloth-domain` had no `proptest` dev-dependency. Added `command/proptests.rs`: random place/remove/transform/recolour, wall and light commands on a fixture scene; the inverse restores the start, its inverse redoes the end, failing commands change nothing. | ✅ `d10a958` |
| C2 | Shared **adapter contract suites** per port (file vs. in-memory `SceneRepository`) do not exist; the strategy already marks this *partly planned*. The in-memory fakes now follow the naming rule (A1), which makes a shared suite straightforward. | 🔲 planned |
| C3 | **Format**: round-trip tests exist; "migration tests from archived fixtures of every past `schemaVersion`" cannot exist yet (only 1.0.0). Property tests on arbitrary maps are missing. | 🔲 planned |
| C4 | **Export**: unit tests on the JSON exist (Foundry 11, UVTT 7, PNG 1); golden files are planned. | 🔲 planned |
| C5 | **MCP**: 24 tests for 50 tools, driven through a fake host. The tool-list test guards the router, but roughly half the tools have no direct test (edit_* family, layers, prefabs, files). | 🔲 |
| C6 | **UI**: 3 tests in 5354 lines. "Thin by design" holds for routing, but `hosted.rs` (1076 lines: widget rows, overlay path building, drop targets) is logic that could be tested without a window. | 🔲 |
| C7 | The ignored test in `mapsloth-adapter-assets` runs against real packs from `PACKS_DIR` by hand. It is opt-in and never runs in CI, but sits next to the rule "test only with synthetic packs". Keep it documented as a local smoke test, or move it to an example. | ℹ️ |
| C8 | Coverage per crate (tests): application 142, tools 59, domain 40, adapter-file 20, adapter-assets 18, render 21, import 12, foundry 11, mcp 24, uvtt 7, plugin-api 5, ui 3, app 0 (composition root). | ℹ️ |

## D. Dependencies and tooling

| # | Finding | Status |
|---|---|---|
| D1 | `cargo deny check` reports 26 crates with duplicate versions, all from the Slint/winit tree. Informational (`multiple-versions = "warn"`). | ℹ️ |
| D2 | cargo-pup 0.1.9 and cargo-deny are installed but `~/.cargo/bin` is not on the default PATH of a non-login shell; `cargo xtask check` fails at the pup step without it. A note in `CONTRIBUTING.md` would save the next contributor the search. | 🔲 |

## Verification on the branch

On `feature/review-cleanup`: `cargo xtask check` passes (fmt, clippy on all
targets, all workspace tests, 31 pup lints), `cargo xtask pup --fixture`
reports all 31 lints firing, and `cargo deny check` passes without warnings
about the policy itself (only the informational duplicate-version notes, D1).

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
