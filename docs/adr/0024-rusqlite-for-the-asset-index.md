# 0024. `rusqlite` for the asset index

- Status: Accepted
- Date: 2026-11-10

## Context
[ADR-0009](0009-content-addressed-asset-store.md) and [0023](0023-asset-store-indexes-packs-in-place.md) keep the asset index in SQLite. Per [0018](0018-dependency-policy.md), a pre-1.0 library needs its own ADR.

## Decision
Use [`rusqlite`](https://crates.io/crates/rusqlite) with the `bundled` feature in `mapsloth-adapter-assets` only (`external-libraries.adl`). It's the ecosystem's standard SQLite binding (used by Firefox's Rust components, Mozilla's application services and countless tools). `bundled` compiles SQLite into the binary, so Windows and macOS need no system SQLite and every platform runs the same SQLite version.

## Consequences
- One self-contained binary; no runtime database dependency.
- Slightly longer clean builds (SQLite's C source is compiled once and cached).
