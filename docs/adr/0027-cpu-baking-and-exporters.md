# 0027. Baking on the CPU, exporters as plugin-API adapters

- Status: Accepted (accepted by the project owner on 2026-11-13, after it had been implemented)
- Date: 2026-11-10

## Context
M5 exports maps to VTTs (Universal VTT, Foundry) and as plain images. Every target needs the map baked into one image at a chosen resolution. Our renderer draws through the window's OpenGL context ([0021](0021-glow-opengl-bindings.md)), which only exists on the UI thread inside Slint's rendering notifier, so a GPU bake would block the UI and couldn't run headless (tests, a future CLI or the MCP server plugin). Exported textures should also be full resolution, not the editor's 512 px texture slots.

## Decision
- **Baking is a pure CPU use case** in `mapsloth-application::bake`: fills (scanline polygon fill, tiled bilinear sampling), then objects bottom to top (inverse-mapped bilinear sampling with rotation, scale and mirroring), tint, Dungeondraft color masks and layer opacity, at `pixels_per_cell` up to 16 384 px per side. It uses only the `AssetImages` and `AssetLookup` ports, so it runs on any thread and is tested with fakes. `LibraryLookup` provides `AssetLookup` from a library connection for background threads.
- **`Exporter`** (plugin API, [0007](0007-plugin-traits-from-day-one.md)) takes the scene and the baked image and writes the target file(s). The built-in exporters are driven adapters named `mapsloth-export-*`: `-image` (PNG), `-uvtt`, `-foundry`. They encode images with `image` ([0025](0025-image-for-decoding-assets.md); adapters only).
- The UI bakes and exports on a background thread with its own library connection and reports missing assets in the status bar.

## Consequences
- Exports don't depend on the GPU, the window or the editor's texture streaming, and they can be tested end to end.
- CPU baking takes about 1 s for a 2000 × 1500 px map; very large maps at high resolution take longer (parallel rows are a later optimization).
- The editor view and the export can differ slightly (the GPU uses mipmaps and 512 px textures).
- The `vttExportBaked` license check needs pack license metadata, which Dungeondraft packs don't carry; it follows once `.slothpack` licenses are imported.
