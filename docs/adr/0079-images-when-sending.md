# 0079. Images when sending: in the world, WebP, only changed ones

- Status: Accepted
- Date: 2026-12-10
- Amends: [0073](0073-direct-foundry-export.md) (where and how images are uploaded)

## Context and problem statement

ADR-0073 uploads every level and door image as PNG on every send, to `Data/mapsloth/<map>/`, under stable names. Measured on a four-level map (2400 × 1800 px a level): 3–9 MB a level, all uploaded again after a change to one wall; a changed image could stay hidden behind Foundry's and the browser's cache; and `Data/mapsloth/` fills with folders of every map of every world. Neither Foundry's file API nor the relay can delete files (Foundry's server accepts only browsing, creating folders and configuring paths besides uploads), so files once written stay.

## Decision

- **In the world:** images go to `worlds/<world id>/scenes/<scene name>/` (names made safe: letters, digits, `-`, `_`), the files named after the scene (`<scene>-1-ground.webp`, `…-foreground`, `…-door-<asset>`), so they belong to the world they are used in and leave with it. The file export keeps its layout (`<export>/`, PNG, ADR-0027) for *Import Data*.
- **Format:** **lossless WebP** (pure Rust through `image`, already a dependency; 20–30 % smaller than PNG, pixel-exact). A connection may choose **Smaller images**: opaque images (ground and lower levels) go as **JPEG** (quality 88; about a fifth of the PNG), transparent ones (upper levels, foregrounds, door images) stay lossless WebP. Lossy WebP would need Google's C library `libwebp` and a C toolchain; not taken.
- **Stable names, a content hash in the address:** files are overwritten under their name; the scene names each as `<path>?v=<hash of the encoded bytes>` (Foundry accepts a query after an image's extension). A changed image has a new address, so it shows at once without a reload, and nothing piles up.
- **Only changed images are uploaded:** if the scene in the VTT names an image's address already (same path, same hash), it isn't uploaded again. `Sent` reports uploaded and unchanged images.

## Consequences

- A re-send after editing walls, lights or one level uploads only what changed (often nothing), and smaller files.
- Renaming a scene starts a new folder; the old one stays on the server (no way to delete files through the API). So do the PNGs of sends before this ADR under `Data/mapsloth/`.
- JPEG may show faint artefacts on close zoom; it's the connection's choice.
