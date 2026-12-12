# Testing Strategy

Decided in [ADR-0010](adr/0010-testing-strategy.md). Rows marked *planned* aren't built yet.

| Layer | Approach |
|---|---|
| Architecture | One cargo-pup rules file per ADL file, one lint per `ASSERT` ([ADR-0017](adr/0017-architecture-checks-with-cargo-pup.md)); runs like Clippy (`cargo xtask pup`) and must fire on the violating fixture. Traceability tests (`cargo test`) check the 1:1 mapping, ADL hashes, `ASSERT` quotes and `pup.ron` freshness. `cargo-deny` enforces bans, licenses and Cargo-level adapter edges. Every PR. |
| Domain | Unit and property tests (proptest): `invert(apply(s)) == s` for every command, door spans survive wall edits; later the spatial index against a brute-force oracle. Pure, no mocks. |
| Application | Use-case tests against in-memory fakes of driven ports (`MemorySceneRepository`, `MemoryRecoveryStore`, `MemoryPrefabStore` from `mapsloth_application::testing`; a fake `AssetLibrary` or `NoAssets`; `SequentialIdGenerator`). Fakes are named after their port like every implementor (`naming.adl`). |
| Adapter contracts | One shared contract test suite per port, run against every implementation. The storage ports have one each (`mapsloth_application::testing`, feature `test-support`: `scene_repository_contract`, `recovery_store_contract`, `prefab_store_contract`), run against the file adapters and the in-memory fakes that other tests use, and `asset_library_contract` (a folder of images), run against `SqliteAssetLibrary`. |
| Format | Round-trip including unknown fields and extensions (the fixture map and `normalize`, which compares JSON numbers by value, come from `sloth_format::testing`, feature `test-support`); property test that arbitrary maps (objects, walls, doors, lights, fills) survive saving and loading exactly (`mapsloth-adapter-file/tests/proptests.rs`). *Planned:* migration tests from archived fixtures of every past `schemaVersion` (only 1.0.0 exists); fluids, paths, terrain and levels in the generator. |
| Assets | Synthetic pack generator only, never purchased packs. Import is idempotent; re-import adds only new hashes; missing packs/assets degrade to placeholders; `vttExportBaked` license check on baked exports (*planned*, once packs carry licenses). |
| Export | Unit tests on the exported JSON, and golden files of the whole Foundry and UVTT documents (`crates/mapsloth-export-*/tests/golden`, compared by `mapsloth_application::testing::assert_golden`; after a deliberate change `MAPSLOTH_BLESS=1 cargo test` rewrites them, review the diff). *Planned:* schema validation. Manual import into a real Foundry instance before each release. |
| Rendering | Tests without GPU (texture slot reuse, instance building, geometry). *Planned:* screenshot regression of the OpenGL renderer. |
| UI | Thin by design: tools, their panels and overlays are tested without a window in `mapsloth-tools` (ADR-0036). The Slint adapter tests its logic without a window: tool-panel rows (`hosted::widget_row` against a `RowImages` stand-in), typed values, drop targets, the Browse tree and the colour wheel. Window tests (ADR-0087, `src/window_tests.rs`) build the real window on Slint's testing backend with in-memory ports and drive its callbacks, without a display or OpenGL (the map isn't drawn). Visual checks run the app in a headless desktop session; they aren't automated. |
| Performance | *Planned (after the MVP, see the roadmap):* benchmarks on a synthetic mega-pack (100k+ assets) for indexing, startup and search in CI, frame times locally. Reported on every PR; gating on `develop` and `main` with a regression threshold once the numbers are stable. |
| Fuzzing | cargo-fuzz targets for zip, `.slothmap`, `.slothpack`, Dungeondraft PCK and `.dungeondraft_map` parsers. *Planned* after v0.1, before the first public release ([ADR-0035](adr/0035-parser-fuzzing-after-v0-1.md)). |
| CI | Linux + Windows matrix; clippy, rustfmt, cargo-deny. |

## Phase 0 exit criteria
- Architecture lints pass on the workspace and every lint fires on the violating fixture.
- The traceability tests fail when an ADL or rules file is orphaned or stale.
- The render spike meets the performance budgets, or a follow-up ADR records the fallback.
