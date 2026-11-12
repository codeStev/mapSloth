# 0047. Broken objects as clipped pieces

- Status: Accepted
- Date: 2026-11-12

## Context
Maps want broken furniture and ruins: an altar split by a blow, a statue shattered around an impact. Packs rarely ship broken variants, and baking new images per break would store pixels in maps, which [0008](0008-no-asset-bundling.md) rules out. The break should look procedural (jagged cracks, smaller shards near the impact) and every piece should stay an ordinary object (move, rotate, layer, arrange, copy, export).

## Decision
- A placed object may carry a **clip**: a polygon in the asset image's coordinates (0..1, x right, y down, before the object's mirroring). Only the image inside it is drawn, hit and baked. In the file: optional `clip` on objects.
- **Breaking** (`application::breaking`) replaces an object with pieces in one undo step: the same asset, transform and appearance, each with its clip, in the original's place in the draw order. The pieces come from a seeded crack network: radial and ring cracks around impact points, or a drawn crack line with branches, subdivided and displaced for jagged edges, then cut out of the object's clip (or whole image) with **i_overlay** (polygon slicing and booleans; stable major version, the engine behind `geo`). Neighbouring pieces share their crack edges exactly. Breaking a piece again cuts within it.
- A **Break tool** (impact points or crack line, pieces, roughness, new pattern, live preview) and an MCP tool `break_object` drive it.
- The renderer keeps one instanced draw call per layer: each instance names its clip's range in a per-layer float texture, and the object shader discards outside the polygon (even–odd) and draws the selection outline along it. Edges of a clip that aren't on the image's own border are cracks: they are darkened over about two pixels, in the editor and in the bake, so pieces left in place read as broken.

## Consequences
- Broken objects cost no storage beyond a few points per piece; exports need no change (the bake honours clips).
- Readers that don't know `clip` keep it (unknown fields are kept) but draw each piece as the whole asset.
- Pieces' rectangles still span the whole image for transforms; outlines, picking, selection bounds and stacking use the clip.
