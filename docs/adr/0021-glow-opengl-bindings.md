# 0021. OpenGL via `glow`, and why not Vulkan

- Status: Accepted
- Date: 2026-11-10

## Context
ADR-0014 chose an own instanced renderer drawing through **OpenGL 3.3 core / ES 3.0**, and ADR-0015 chose Slint as the UI toolkit. ADR-0014 left the binding crate open (`glow` vs. `gl`). The project owner asked why OpenGL rather than Vulkan.

What Slint 1.18 hands to our code for drawing inside its window (checked in its source, `GraphicsAPI`):

| API | Status |
|---|---|
| OpenGL (`NativeOpenGL`) | stable |
| wgpu (Vulkan/DX12/Metal) | only behind `unstable-wgpu-29`/`-30`, tied to wgpu versions; fails the maturity bar ([0018](0018-dependency-policy.md)) |
| Vulkan | Slint can render *itself* with Skia/Vulkan, but has no hook for our own Vulkan drawing |

## Decision
- The map renderer uses **OpenGL** (3.3 core / ES 3.0), the only stable integration point Slint offers.
- Bindings: [`glow`](https://crates.io/crates/glow) (pre-1.0, so this ADR per [0018](0018-dependency-policy.md)). It's the ecosystem's standard OpenGL binding (used by Slint's own FemtoVG renderer, egui, wgpu's GL backend and Servo), so it adds no new dependency to the tree. The alternative `gl` crate is stable but unmaintained and lacks ES/WebGL support.
- `glow` is used only in `mapsloth-render` (`external-libraries.adl`). The UI passes the GL loader through the `Viewport` port without depending on `glow`.

## Why not Vulkan
- Not reachable through Slint without unstable features (see table).
- No benefit for this workload: the renderer draws a whole map in a few instanced draw calls; the spikes measured 200k sprites at the 120 Hz cap with < 0.5 ms CPU per frame. Vulkan's advantages (multithreaded command recording, low per-draw-call overhead, compute) don't apply.
- Roughly 10× more renderer code (memory, synchronization, swapchain), and no native macOS support (needs MoltenVK).

## Consequences
- Works on Linux (Mesa/NVIDIA), Windows and macOS. macOS OpenGL is deprecated but functional; flaky Windows GL drivers can be mitigated with ANGLE if needed.
- **Upgrade path:** when Slint stabilizes its wgpu integration, a wgpu renderer (and through it Vulkan/DX12/Metal) replaces `mapsloth-render`'s internals and the context hand-off in the `Viewport` port. Domain, application and UI stay unchanged.
