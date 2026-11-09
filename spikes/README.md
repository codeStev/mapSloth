# Render benchmarks (ADR-0004 spike, follow-up ADR-0014)

Throwaway code. Question: which UI framework can host a battlemap viewport that stays smooth with huge maps and asset packs?

All variants draw the same synthetic scene from `bench-common`: 200×200 cells, 20k rotated sprites, 500 wall polylines and 200 lights. They follow the same scripted camera (overview, mid zoom, close zoom, zoom sweep) and report the same metrics. `PACKS_DIR` swaps in real textures sampled from `.dungeondraft_pack` files (read-only, never committed).

```
cargo build --release && (cd render-gpui && cargo build --release)
python3 run_all.py [--packs DIR] [--phase-secs 5] [--only NAME]
```
Benchmark windows must stay visible: KWin stops presenting frames to hidden windows (those runs show `fail`).

## Variants
| Crate | Mode | What it does |
|---|---|---|
| `render-gpui` | — | GPUI 0.2.2 `canvas` primitives (first spike, see its README) |
| `render-egui` | `native` / `custom` | egui painter meshes / own wgpu renderer in a paint callback |
| `render-iced` | `native` / `custom` | iced canvas images / own wgpu renderer in a shader widget |
| `render-slint` | `native` / `culled` / `gl` | `Image` elements bound to camera properties / model with only visible sprites / own OpenGL renderer as underlay (FemtoVG backend) |
| `render-gtk` | `native` / `gl` | GSK snapshot texture nodes / own OpenGL renderer in a `GLArea` |
| `render-tauri` | — | WebGL2 in the system WebView |

"Own renderer" means the same design everywhere (`bench-common/src/gpu.rs`, `gl.rs`, `render-tauri/ui/main.js`): every instance uploaded to the GPU once, the camera as the only per-frame update, one instanced draw call for all sprites from a texture array with mipmaps, and additive lights. For the OpenGL variants, `VERIFY=1` reads back the framebuffer to prove sprites are actually drawn.

## Results (2026-11-10)
Arch Linux, KDE Plasma (Wayland), RTX 2070 Super, 120 Hz display: **120 fps is the cap**, because Wayland ignores `VSYNC=0`. fps per camera phase, CPU = per-frame preparation time p50 in the overview phase.

| Load | Variant | Overview | Mid | Close | Sweep | CPU (ms) |
|---|---|---|---|---|---|---|
| 20k synthetic | gpui canvas (0.2.2) | 11 | 120 | 114 | 108 | 72.04 |
| 20k synthetic | egui native | 120 | 120 | 120 | 120 | 0.94 |
| 20k synthetic | egui + wgpu callback | 120 | 120 | 120 | 120 | 0.02 |
| 20k synthetic | iced canvas | 119 | 120 | 120 | 120 | 2.18 |
| 20k synthetic | iced + shader widget | 120 | 120 | 120 | 120 | 0.26 |
| 20k synthetic | slint elements | 11 | 36 | 42 | 29 | 61.03 |
| 20k synthetic | slint culled model | 1 | 19 | 120 | 57 | 1248.39 |
| 20k synthetic | slint + GL underlay | 120 | 120 | 120 | 120 | 0.48 |
| 20k synthetic | gtk4 snapshot (GSK) | 6 | 30 | 45 | 26 | 7.97 |
| 20k synthetic | gtk4 GLArea | 120 | 120 | 120 | 120 | 0.02 |
| 20k synthetic | tauri 2 + WebGL2 | 62 | 62 | 62 | 62 | 0.00 |
| 200k stress | egui native | 54 | 120 | 120 | 115 | 7.58 |
| 200k stress | egui + wgpu callback | 120 | 120 | 120 | 120 | 0.02 |
| 200k stress | iced canvas | 24 | 120 | 120 | 104 | 14.92 |
| 200k stress | iced + shader widget | 120 | 120 | 120 | 120 | 0.26 |
| 200k stress | slint + GL underlay | 120 | 120 | 120 | 120 | 0.47 |
| 200k stress | gtk4 GLArea | 120 | 120 | 120 | 120 | 0.02 |
| 200k stress | tauri 2 + WebGL2 | 62 | 62 | 62 | 62 | 0.00 |
| 20k real (2000 FA textures) | gpui canvas (0.2.2) | 11 | 120 | 120 | 106 | 70.79 |
| 20k real (2000 FA textures) | egui native | 113 | 120 | 120 | 120 | 2.16 |
| 20k real (2000 FA textures) | egui + wgpu callback | 120 | 120 | 120 | 120 | 0.02 |
| 20k real (2000 FA textures) | iced canvas | 37 | 55 | 120 | 86 | 2.28 |
| 20k real (2000 FA textures) | iced + shader widget | 120 | 120 | 120 | 120 | 0.25 |
| 20k real (2000 FA textures) | slint elements | 12 | 43 | 47 | 34 | 55.84 |
| 20k real (2000 FA textures) | slint culled model | 1 | 19 | 120 | 65 | 1370.84 |
| 20k real (2000 FA textures) | slint + GL underlay | 120 | 120 | 120 | 120 | 0.48 |
| 20k real (2000 FA textures) | gtk4 snapshot (GSK) | 4 | 30 | 50 | 29 | 8.00 |
| 20k real (2000 FA textures) | gtk4 GLArea | 120 | 120 | 120 | 120 | 0.02 |
| 20k real (2000 FA textures) | tauri 2 + WebGL2 | 62 | 62 | 62 | 62 | 0.00 |

The 200k stress load only ran for variants that held 120 fps at 20k.

## Findings
1. **Every variant with our own instanced renderer holds the 120 Hz cap**, even at 200k sprites, with ≤ 0.5 ms CPU per frame. The toolkit hosting it barely matters for map performance.
2. **No mature toolkit's built-in drawing is enough.** Slint elements reach 11–47 fps, and swapping a culled model re-instantiates components (1.2 s per frame). GTK's GSK snapshot reaches 4–50 fps, and stays slow with only 61 sprites on screen (cause not found).
3. **egui and iced painters are decent** up to ~20k sprites but degrade at 200k, and iced suffers with many distinct textures. Both are pre-1.0 and fail the maturity bar anyway.
4. **Tauri/WebKitGTK caps at 62 fps** on a 120 Hz display and needs `WEBKIT_DISABLE_DMABUF_RENDERER=1` on NVIDIA + Wayland. WebViews are ruled out.
5. **Slint's GL underlay needs the FemtoVG (OpenGL) backend.** With the Skia/Vulkan backend there's no GL context and the transparent window is see-through. Slint's Skia backend also ran out of Vulkan memory with atlas pages plus `source-clip`.
6. **Real assets (126k textures in 48 FA packs):** indexing all pack file tables takes ~190 ms; decoding 2,000 textures takes ~2 s on 16 threads. Load lazily.

## Conclusion
Own instanced GPU renderer, hosted in a mature native toolkit: GTK4 (`GLArea`) or Slint (OpenGL underlay). See ADR-0014.

# UI prototypes: GTK4 vs. Slint (ADR-0015)

Same functionality in both, sharing `proto-common` (asset index over all packs, background decoding with newest-first scheduling, map state, the updatable OpenGL map renderer, metrics):

- Toolbar with tool toggles and asset search; resizable panes: layers | map | asset browser.
- Virtualized asset grid over **all 126,475 object textures** of the 48 FA packs, thumbnails (96 px) decoded on background threads.
- Map: our OpenGL renderer (GTK `GLArea` / Slint underlay clipped to the map area); drag to pan, wheel to zoom, click to place the selected asset (decoded and uploaded into the texture array on demand).

```
PACKS_DIR=<dir> cargo run --release -p proto-gtk     # or proto-slint
AUTO=1 PACKS_DIR=<dir> ./target/release/proto-gtk    # scripted benchmark
```

## Results (2026-11-10, same machine, real packs, 3 runs each, typical run shown)
| Measurement | GTK4 (gtk4-rs 0.11, GTK 4.24) | Slint 1.18 (FemtoVG) |
|---|---|---|
| Index 126,475 assets | ~200 ms | ~200 ms |
| First frame after start | 1.30 s | **1.06 s** |
| Peak RSS | 1.28–1.41 GB | **0.91–0.93 GB** |
| Idle | 120 fps | 120 fps |
| Scroll asset grid at 3000 px/s | 120 fps, p99 8.5 ms | 120 fps, p99 9.6 ms |
| Scroll grid + pan map | 120 fps, p99 8.6 ms | 120 fps, p99 9.1 ms |
| Search "tree" + scroll | 92 fps, p95 22 ms | **118 fps**, p95 9.9 ms |
| Thumbnail latency p50 / p95 | 4 ms / 1.75 s | 2 ms / **80 ms** |

Notes:
- GTK's `GridView` binds (and therefore requests) far more cells than are visible, so during fast scrolling the decode queue fills with off-screen work; that's where the 1.75 s p95 comes from. Fixable with request throttling on our side, but it's GTK behaviour we'd have to work around.
- The shared GL renderer and texture array dominate memory in both; the ~400 MB difference is toolkit overhead.
- GTK's `GLArea` offers no GL function loader; we load through libepoxy (shipped with GTK on all platforms). Slint hands the loader to the rendering notifier, so the same code works on every platform.
- Slint lacks a splitter and grid view widget; the prototype builds both from primitives in ~30 lines of `.slint`.

## Windows
No Windows machine is available. `.github/workflows/ui-prototypes.yml` builds both prototypes on Linux and Windows (Slint with MSVC, GTK via MSYS2 UCRT64) and uploads the `.exe`s. Not run yet: the repo has no GitHub remote. Running them in CI needs a software OpenGL drop-in (Mesa llvmpipe) because hosted runners have no GPU.
