# Testing Strategy

Decided in [ADR-0010](adr/0010-testing-strategy.md).

| Layer | Approach |
|---|---|
| Architecture | One cargo-pup rules file per ADL file, one lint per `ASSERT` ([ADR-0017](adr/0017-architecture-checks-with-cargo-pup.md)); runs like Clippy (`cargo xtask pup`) and must fire on the violating fixture. Traceability tests (`cargo test`) check the 1:1 mapping, ADL hashes, `ASSERT` quotes and `pup.ron` freshness. `cargo-deny` enforces bans, licenses and Cargo-level adapter edges. Every PR. |
| Domain | Unit and property tests (proptest): `invert(apply(s)) == s` for every command, door spans survive wall edits, spatial index matches a brute-force oracle. Pure, no mocks. |
| Application | Use-case tests against in-memory fakes of driven ports (fake `SceneRepository`, `AssetCatalog`, fixed `Clock` and `IdGenerator`). |
| Adapter contracts | One shared contract test suite per port, run against every implementation (e.g. file and in-memory `SceneRepository`). |
| Format | Round-trip including unknown fields and extensions; migration tests from archived fixtures of every past `schemaVersion`; property tests on arbitrary maps. |
| Assets | Synthetic pack generator only, never purchased packs. Import is idempotent; re-import adds only new hashes; missing packs/assets degrade to placeholders; `vttExportBaked` license check on baked exports. |
| Export | Golden-file snapshots (insta) for Foundry and UVTT plus schema validation. Manual import into a real Foundry instance before each release. |
| Rendering | Draw-list tests without GPU (culling, LOD selection, atlas eviction). Screenshot regression only after the render spike has picked a backend. |
| UI | Thin by design; toolkit test support for a few key interactions. |
| Performance | Criterion benchmarks plus an app-level benchmark on a synthetic mega-pack (100k+ assets). Reported on every PR; gating on `develop` and `main` with a regression threshold. |
| Fuzzing | cargo-fuzz targets for zip, `.slothmap`, `.slothpack` and Dungeondraft PCK parsers. Part of the MVP. |
| CI | Linux + Windows matrix; clippy, rustfmt, cargo-deny. |

## Phase 0 exit criteria
- Architecture lints pass on the workspace and every lint fires on the violating fixture.
- The traceability tests fail when an ADL or rules file is orphaned or stale.
- The render spike meets the performance budgets, or a follow-up ADR records the fallback.
