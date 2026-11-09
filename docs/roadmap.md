# Roadmap

Scope decided in [ADR-0013](adr/0013-mvp-scope-and-platforms.md).

## MVP (v0.1)
**In scope**
- Open/save `.slothmap` (hash + pack references, no bundling, graceful missing-asset handling); autosave journal.
- Pack import (`.slothpack`, `.dungeondraft_pack`, image folders) into the private asset store.
- Virtualized asset browser that stays fast with 100k+ assets; tag/category search.
- Viewport: pan/zoom, square grid, layers (visibility, opacity, order).
- Tools: select/transform, place, scatter, wall, door/window, light, floor/terrain brush, notes. Undo/redo throughout.
- Basic 2D vision/light preview.
- Export: Foundry VTT and Universal VTT.
- Linux and Windows builds.

**Out of scope for v0.1:** Roll20, fluids, portals and cross-map links, scene states/triggers, hex grids, `.dungeondraft_map` import, WASM mods, pack builder, paths/roads, macOS.

## Phases
| Phase | Duration | Content |
|---|---|---|
| 0 — Foundations & spikes | ~3–4 wks | `git init` with gitflow branches, Cargo workspace, CI, ADL rules with 1:1 architecture tests and traceability meta-test, `sloth-format` round-trip, asset-store prototype on a synthetic mega-pack, GPUI render spike. **Go/no-go on render approach.** |
| 1 — Walking skeleton | ~4 wks | End-to-end through all layers: place object → undo → save/load. |
| 2 — Core authoring | ~6–8 wks | Layers, walls, doors, lights, terrain, scatter, asset browser/search, inspector, vision preview. |
| 3 — Export & polish | ~4–6 wks | Foundry + UVTT exporters, bake pipeline, packaging (AppImage, MSI), docs. **Release v0.1.** |

## After the MVP
- **v0.2:** Roll20 (feasibility research first), fluids, hex grids, paths/roads, Dungeondraft map import.
- **v0.3:** Portals and multi-map links, scene states/triggers, rich notes, prefabs/stamps.
- **v0.4 — Modding:** freeze `mapsloth-plugin-api` as 1.0; WASM runtime (wasmtime, component model, WIT), capability permissions, mod manager UI, example mods.
- **v1.0:** Pack builder (`.slothpack` + `.dungeondraft_pack`), macOS, extract shared crates into a suite-wide repo.

## Open questions (resolved in Phase 0 via ADRs)
- ~~Render path~~ decided in ADR-0014 (own OpenGL renderer); ~~UI toolkit~~ decided in ADR-0015 (Slint). Open: GL binding crate (`glow` vs. `gl`).
- MapSloth's license (affects which Slint license applies; required before the first public release).
- Windows runtime verification without a Windows machine (software OpenGL in CI, or testers).
- Suite brand vs. `sloth` naming for the shared format.
- Roll20 export feasibility.
- Foundry target version.
- GPU texture format policy.
- Architecture test library (Archaven vs. `arch_test_core` vs. custom `syn`-based checker).
