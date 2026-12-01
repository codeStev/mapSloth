# 0007. Plugin traits from day one, WASM later

- Status: Accepted, amended by [0038](0038-mcp-server-plugin.md) (Service plugins)
- Date: 2026-11-09

## Context
MapSloth must support native modding. A sandboxed runtime (WASM) is a large investment and would slow the MVP, but an extension API designed late tends to be shaped by internal shortcuts.

## Considered Options
1. WASM mods from the start.
2. Rust plugin traits from the start, WASM runtime later.
3. Data-only mods (packs, styles, presets).
4. Keep features internal until the WASM phase.

## Decision
Option 2.
- `mapsloth-plugin-api` defines `Tool`, `Exporter`, `Importer`, `AssetSource` (later `LayerKind`).
- Built-in features (wall tool, light tool, Foundry exporter, …) are implemented through these traits and registered in the composition root, so the API is dogfooded from day one.
- Third-party Rust crates can implement the traits at compile time.
- No stability promise for the API until v0.4, when it is frozen as 1.0 and a WASM runtime (wasmtime, component model, WIT interfaces, capability-based permissions) is added.

## Consequences
- The extension surface is proven by our own features before it is frozen.
- Breaking API changes before v0.4 are allowed but must be recorded.
- Untrusted mods are only possible after the WASM phase.
