# 0118. Image formats for file exports

- Status: Proposed
- Date: 2026-12-24
- Refines: [0027](0027-cpu-baking-and-exporters.md) (file exports wrote PNG only), [0079](0079-images-when-sending.md) (the formats when sending)

## Context
File exports write PNG, which gets large: a Universal VTT file with a detailed map reaches 15–20 MB. Sending to Foundry already uses lossless WebP or JPEG.

## Considered Options
1. **A choice in the export dialog,** for every export format: PNG, lossless WebP, JPEG.
2. WebP always: not every VTT that reads Universal VTT files is known to take it.
3. Separate exporters per image format: nine entries in the menu.

## Decision
Option 1, PNG stays the default.
- **Plugin API:** `ImageFormat`, and `Exporter::with_images`, which returns the same exporter writing that format, or `None` if there is no choice. `export` and its callers stay as they are.
- **JPEG** (quality 88) has no transparency: a Foundry scene's see-through images are WebP then. A plain image or Universal VTT file is one opaque image; anything see-through in it becomes white.
- **Encoding** is in `mapsloth-image-encoding`, a helper crate for the exporters and the Foundry link, which had their own copies. Export adapters may not use each other; the architecture rules name the crate and keep it free of adapters.
- **The choice** is one setting for all formats, kept with the export resolution. A file name's own extension (`.webp`) wins over it. MCP's `export_map` takes `images`.

## Consequences
- WebP images are limited to 16383 pixels per side; larger exports fail with a message that says so.
- With JPEG, a Foundry export asks about existing files in both formats, since an image's transparency is known only once it is baked.
- An earlier export's images in another format stay in the folder.
- Lossy WebP is still out: it needs `libwebp` (0079).
