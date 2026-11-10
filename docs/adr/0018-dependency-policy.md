# 0018. Dependency policy

- Status: Accepted
- Date: 2026-11-10

## Context
MapSloth is meant to be maintained long-term. The project owner set two constraints during Phase 0: only **mature** dependencies, and **no web renderer or WebView**. Many de-facto standard Rust libraries are still pre-1.0 despite stable APIs and very broad use (e.g. `glow`, `rusqlite`, `image`, `sha2`, `criterion`).

## Decision
- **Frameworks** (UI toolkit, rendering stack, application frameworks) need a stable 1.x API **and** broad production use.
- **Libraries** may be pre-1.0 if they are the ecosystem standard for their job with broad production use. **Each pre-1.0 library gets its own ADR** stating why it qualifies.
- Notable 1.x libraries get an ADR when they affect the architecture (e.g. a storage engine), not for every small utility.
- **Dev-only tooling** may use documented exceptions (e.g. [0017](0017-architecture-checks-with-cargo-pup.md), cargo-pup).
- **No web renderer or WebView** anywhere (e.g. Tauri, wry, Electron, WebKitGTK).
- `cargo-deny` enforces this in CI. Banned: `gpui`, `egui`, `eframe`, `iced`, `bevy`, `tauri`, `wry`, `webkit2gtk`. Platform libraries are restricted to their adapter crates via `wrappers` (e.g. `slint` → `mapsloth-ui-slint`). Licenses are checked against an allowlist; MapSloth's own license and Slint's licensing are still open ([0015](0015-ui-toolkit.md)).

## Consequences
- Adding a dependency is a deliberate act with a written rationale.
- The ADR index doubles as the list of notable dependencies.
