# 0134. Mods as WebAssembly components

- Status: Proposed
- Date: 2026-12-25
- Extends: [0007](0007-plugin-traits-from-day-one.md), [0036](0036-tool-interface.md), [0057](0057-licensing.md)

## Context
ADR-0007 promised a sandboxed runtime for mods by others, and a stable API. The Rust plugin traits have since carried all built-in tools and formats. They can't be that stable API themselves: they hand out the application's own types (`SceneEditor`, `Selection`, the domain model), which change with the app and are GPL, and a mod in Rust would have to be built with the app.

## Considered Options
**What is stable:**
1. **A WIT interface of its own, `mapsloth:mods@1.0.0`**, with plain records in grid units; the runtime maps it onto the plugin traits.
2. The Rust crate `mapsloth-plugin-api` as 1.0, with everything it hands out.

**The runtime:**
1. **`wasmtime`** with the component model: 1.0 and beyond, broadly used, capabilities by what is linked. Interprets (Pulley) where code can't be compiled at run time.
2. `wasmi` or `wasm3`: small, but no component model, so an interface format of our own.
3. A scripting language (Lua, Rhai): simple mods are simpler, but one language, and our own binding for each call.

**What a mod may do:**
1. **It asks in its manifest, the user allows it when installing**, and only that is linked.
2. Every mod may do everything the interface offers.

## Decision
The first option each time.
- **Interface:** `crates/mapsloth-mods/wit/mods.wit`, MIT (ADR-0057). A mod exports any of `commands`, `tools`, `exporters` and `importers` and imports `map-read`, `map-edit`, `assets`, `canvas` (its overlay, panel and status line) and `log`. Within 1.x it only grows; `"api": 1` in the manifest names the major version. `mapsloth-plugin-api` stays the internal side and keeps changing.
- **File:** `.slothmod`, a zip of `mod.json` (id, name, version, author, description, capabilities) and `mod.wasm`.
- **Runtime:** the adapter `mapsloth-mods` implements the new plugin trait `ModRuntime`; a mod's parts arrive as `Tool`, `Exporter`, `Importer` and the new `MapCommand`, so the session and the UIs treat them like built-in ones. Compiled on the desktop, interpreted on Android.
- **Capabilities:** `read-map`, `edit-map`, `read-assets`. There is no WASI: no files, network, clock or randomness. A mod whose code imports more than its manifest asks for is refused, and so is one whose file asks for more than was allowed. What is allowed is kept in the user's settings; a mod that only lies in the folder stays off.
- **Limits:** 1 s for an event of a tool, 30 s for a command, import or export, 256 MB of memory. Then the mod is stopped.
- **Edits go through commands** as everywhere (ADR-0006): a mod's command, or a press-to-release of its tool, is one step to undo, and is taken back if the mod fails. Every value from a mod is checked against the limits typed values have.
- **Files:** an exporter hands back bytes and says beforehand which files beside the main one it may write; MapSloth writes them and asks before replacing any. An importer gets the bytes of the picked file.
- **Mod manager** in both UIs: install, switch on and off, remove, what each may do, why it doesn't run, its log.
- **Examples** in `mods/`, MIT, a workspace of their own, built by `cargo xtask mods` (which uses `wit-component`, pre-1.0, the Bytecode Alliance's own tool for it and only a build tool). The built files are in the repository, so tests need no WebAssembly toolchain.

## Consequences
- Mods in any language with component tooling (Rust, C, Go, JavaScript, Python), one file for all platforms.
- `wasmtime` adds about 40 crates and some megabytes to the app, and needs updating for its security fixes. We use its long-term releases (every twelfth), which get fixes for two years: now 36, since 48 doesn't build with the compiler cargo-pup is tied to ([0017](0017-architecture-checks-with-cargo-pup.md)); `cargo deny` tells when one is out.
- A mod sees a simplified map: terrain, liquids, portals and prefabs aren't in 1.0.
- Mods aren't signed; the author named is what the file says. The sandbox, not trust, is the protection.
- There is no place yet to find mods.
