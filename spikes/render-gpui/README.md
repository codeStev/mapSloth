# Render spike: GPUI `canvas` primitives (ADR-0004, option 1)

Throwaway code. Question: can GPUI 0.2.2's `canvas` + `paint_image`/`paint_path` draw a battlemap with 20k sprites, walls and lights within the budget (60 fps pan/zoom at 20k visible sprites)?

## Run
```
cargo run --release                 # scripted benchmark, prints results, quits
INTERACTIVE=1 cargo run --release   # drag to pan, wheel to zoom
```
Knobs (env vars): `SPRITES`, `UNIQUE`, `ROT_BUCKETS`, `WALLS`, `LIGHTS`, `VRAM_MB`, `GEN_BUDGET_MS`, `PHASE_SECS`, `LAYER` (see `src/main.rs`).

Build note: `patches/xattr` is a one-line patch. `libc >= 0.2.191` no longer exports `ENOATTR` on Linux, but gpui 0.2.2 → gpui_http_client → zed-async-tar → xattr 0.2.3 still uses it.

## Setup
- Synthetic scene: 200×200 cells, 20k sprites (0.5–3 cells, random rotation, 200 unique procedurally generated textures), 500 wall polylines, 200 light polygons.
- Uniform-grid culling, 4 texture LODs (256/128/64/32 px), rotation via CPU-pre-rotated textures in 15° buckets (LRU cache with `drop_image`, 4 ms/frame generation budget).
- Machine: Arch Linux, Wayland, RTX 2070 Super, 120 Hz display (8.33 ms = vsync cap).

## Results (2026-11-09)

Default (per-primitive draw order):

| Phase | Visible sprites | Avg fps | CPU paint p50 | of which sprites |
|---|---|---|---|---|
| Overview (whole map) | 20,000 | **11** | **70.8 ms** | 66.3 ms |
| Mid zoom (32 px/cell) | ~760 | 120 | 1.9 ms | 1.8 ms |
| Close zoom (128 px/cell) | ~60 | 120 | 0.1 ms | 0.03 ms |
| Zoom sweep | ~900 | 109 | 2.0 ms (p99 14 ms) | |

Without rotation, walls and lights, overview is still 63.7 ms: the cost is sprite submission itself.

With `LAYER=1` (all sprites in one `paint_layer`):

| Phase | Avg fps | CPU paint p50 |
|---|---|---|
| Overview, 20k sprites | 61 | 4.2 ms |
| Overview, 50k sprites | 25 | 8.0 ms |
| Close zoom | 41 (!) | 3.0 ms |

### Real assets (local only, not committed)
`PACKS_DIR=<dir with .dungeondraft_pack files>` samples real object textures instead of synthetic ones. Run against 48 Forgotten Adventures packs (7.8 GB, 132,858 files), `UNIQUE=2000`:

| Measurement | Result |
|---|---|
| Index file tables of all 48 packs | **191 ms** for 126,475 object textures |
| Decode 2,000 sampled textures (16 threads) | 2,053 ms (65.9 MB compressed, avg ~460 px, max 5,120 px) |
| Overview, default | 10.8 fps, paint p50 72.5 ms |
| Overview, `LAYER=1` | 38.4 fps, paint p50 8.4 ms |
| Mid / close zoom, both modes | 120 fps (vsync cap) |
| Rotated cache after run | ~350 MB, never hit eviction |

Extrapolated, eagerly decoding all 126k textures would take over 2 minutes even on 16 threads. That confirms ADR-0009: index eagerly, decode lazily. The `LAYER=1` close-zoom slowdown from the synthetic run did not reproduce with real textures.

## Findings
1. **Per-sprite cost is GPUI's draw-order computation.** Every primitive outside a layer is inserted into a `BoundsTree` to compute its order. With thousands of overlapping sprites this costs ~3 µs per sprite (66 ms for 20k).
2. **`paint_layer` removes that cost but breaks stacking.** Inside a layer all primitives share one order, and `Scene::finish` then sorts sprites by `(order, tile_id)`. Overlapping sprites are drawn in atlas order, not placement order. Unusable for maps as-is.
3. **Unexplained:** with `LAYER=1`, close zoom drops to 41 fps although CPU paint is 3 ms. Time is lost after paint (scene finish, renderer or GPU). Not investigated further.
4. **No rotation for textured sprites.** `PolychromeSprite` has no transform (only monochrome SVG sprites do). The workaround is CPU pre-rotation: 15° buckets cost ~300 MB of cached textures after a short session, quantize angles, and stall frames when new rotations appear (fallbacks visible in the zoom sweep).
5. **No custom blend modes or shaders.** Lights can only be translucent normal-blended polygons. Additive light, multiply darkness, soft shadows and fog of war aren't expressible.
6. **Normal editing zooms are fine.** At ≤ ~1–2k visible sprites the viewport runs at the 120 Hz cap with < 2 ms paint.
7. **GPUI's atlas never evicts on its own.** `drop_image` works for manual eviction.
8. Startup: generating 200 synthetic textures × 4 LODs takes ~0.9 s on one thread. Real packs will need background decoding.

## Conclusion
Option 1 (GPUI primitives only) **fails the budget** for zoomed-out views and **can't express** rotation and light blending properly. It's viable only combined with a baked tile pyramid for low zoom levels, and even then rotation and lighting remain compromised.

The next step is deciding between:
- **2. Own wgpu renderer for the viewport.** GPUI 0.2.2 has no surface primitive on Linux/Windows (`paint_surface` is macOS-only), so this means either rendering offscreen and handing frames to GPUI as images (needs a GPU→CPU copy per frame), or forking GPUI to add a surface/texture primitive.
- **3. CPU-composited tile cache.** Bake layers into tiles (CPU, background threads), show tiles via `paint_image`, draw only the edited selection live. Full control over rotation and blending, but slower updates on edits.

The decision is recorded as a follow-up ADR.
