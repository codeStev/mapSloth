# 0004. GPUI as UI framework, rendering decided by spike

- Status: Superseded by [0014](0014-own-gpu-renderer-in-native-toolkit.md)
- Date: 2026-11-09

## Context
MapSloth is a native Rust desktop app built with GPUI (Zed's UI framework). The main motivation for the project is Dungeondraft's poor performance with huge asset packs, so the map viewport is the most performance-critical part.

GPUI offers a `canvas` element with prepaint/paint callbacks and primitive painting (quads, paths, images, text). A public hook for custom shaders or an embedded wgpu surface could not be confirmed. GPUI and `gpui-component` are pre-1.0 and have breaking releases.

## Considered Options
1. Render the map with GPUI `canvas` primitives.
2. Embed a custom wgpu surface in the GPUI window.
3. CPU-composited tile cache uploaded as images to GPUI.

## Decision
- GPUI is the UI framework. It is pinned to a specific git revision and updated deliberately.
- `gpui-component` may be used for generic widgets (panels, trees, inputs), never for the viewport.
- Rendering sits behind the `Viewport` port ([0002](0002-hexagonal-architecture.md)), which consumes a backend-neutral draw list.
- **Which option (1–3) implements the viewport is decided by a Phase 0 spike**: render 20k sprites plus walls and light polygons with culling, LOD and a texture atlas. Budget: 60 fps pan/zoom at 20k visible sprites, cold start under 2 s with 100k indexed assets. The result is recorded in a follow-up ADR.

## Consequences
- The rest of the app is independent of the rendering outcome.
- Phase 0 carries a real go/no-go risk for option 1.
- GPUI upgrades are explicit, reviewed events.
