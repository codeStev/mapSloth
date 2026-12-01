# 0014. Own GPU map renderer hosted in a mature native toolkit

- Status: Accepted
- Date: 2026-11-10
- Supersedes: [0004](0004-gpui-and-render-spike.md)

## Context
ADR-0004 chose GPUI and left the viewport rendering to a spike. Two spikes were run ([`render-gpui`](https://github.com/codeStev/mapSloth/blob/feature/render-spike/spikes/render-gpui/README.md), [benchmark matrix](https://github.com/codeStev/mapSloth/blob/feature/render-spike/spikes/README.md); spikes live only on feature branches, see [0016](0016-spikes-stay-on-feature-branches.md)):

- GPUI 0.2.2 `canvas` primitives: 11 fps with 20k visible sprites (draw-order computation per primitive), no rotation for textured sprites, no blend modes or shaders. GPUI is also pre-1.0 with frequent breaking changes, and its crates.io release doesn't build against current `libc` without a patch.
- Additional constraints set by the project owner: only **mature** dependencies (stable API plus broad production use) and **no web renderer/WebView**.
- Every framework's built-in drawing failed for map content. Our own instanced renderer (instances uploaded once, one draw call, texture array with mipmaps, additive lights) held the 120 Hz cap with 200k sprites and ≤ 0.5 ms CPU per frame in every host tested.

## Considered Options
1. Stay with GPUI (patched for rotation, or forked).
2. egui or iced with our wgpu renderer (fast, but pre-1.0 → fails the maturity bar).
3. Tauri 2 + WebGL (WebView → ruled out; also capped at 62 fps on 120 Hz).
4. **GTK4 (gtk4-rs) + our OpenGL renderer in a `GLArea`.**
5. **Slint 1.x + our OpenGL renderer as an underlay (FemtoVG backend).**

## Decision
- GPUI is dropped (fails maturity and rendering requirements).
- The map viewport is rendered by **our own instanced GPU renderer** behind the `Viewport` port (ADR-0002), including in-map overlays (selection, handles, previews, grid, labels).
- The renderer targets **OpenGL 3.3 core / ES 3.0**, the API both mature native toolkits hand out.
- The UI toolkit is either **GTK4 or Slint**. The choice is deferred to a UI prototype (panel layout + virtualized asset browser over 126k real thumbnails + embedded viewport, on Linux and Windows) and recorded in a follow-up ADR.

## Consequences
- Map performance no longer depends on the toolkit. Swapping toolkits only touches the UI adapter.
- We own the renderer (shaders, texture streaming, mipmaps), which is a new maintenance responsibility.
- Plugin tools describe overlays as renderer primitives and options as schemas, never as toolkit widgets.
- Open: the GL binding crate. `glow` (0.18) is the de-facto choice (used by egui, Slint, Servo) but pre-1.0; the alternative is `gl` (0.14, generated bindings, stable for years). Decide in the follow-up ADR.
- On Slint, the underlay requires the OpenGL (FemtoVG) backend; Skia/Vulkan offers no GL context.
- The UI adapter crate named `mapsloth-ui-gpui` in ADR-0002 becomes `mapsloth-ui-<toolkit>` (e.g. `mapsloth-ui-gtk`); the hexagonal structure is unchanged.
- No Windows machine is available to the project; Windows is verified via CI (see the follow-up ADR on the toolkit).
