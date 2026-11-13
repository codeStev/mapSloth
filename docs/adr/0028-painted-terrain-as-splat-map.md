# 0028. Painted terrain as a splat map in the map file

- Status: Accepted (accepted by the project owner on 2026-11-13, after it had been implemented), amended by [0056](0056-paint-on-layers.md) (paint sheets on layers)
- Date: 2026-11-10

## Context
M6 adds terrain painting: blending several ground textures (grass, dirt, stone) with a soft brush, like Dungeondraft's terrain. Floor fills ([0026](0026-floor-fills-in-the-map-format.md)) cover polygons with one texture each and can't blend. The `.slothmap` container holds only `map.json` ([0008](0008-no-asset-bundling.md) forbids embedded assets; binary side files would need container changes).

## Decision
- A scene has at most one **terrain**: four texture slots (content hashes, each with a scale) and a **weight map** covering the whole map at 4 samples per cell (stored with the map, so other resolutions read fine). Each sample holds one byte per slot; the weights add up to 255.
- In `map.json` it is a top-level `terrain` object: `slots` (hash or `null`), `scales`, `samplesPerCell`, `width`, `height`, and `weights` as **base64** of the row-major bytes. Base64 inside the JSON keeps the container a single file; zip deflate compresses it well.
- Painting is a brush that moves the samples under it towards one slot with a smooth falloff. Each dab is a `PaintTerrainCommand` holding only the changed rectangle (inverse = the old rectangle), and a drag is grouped into one undo step.
- Terrain is drawn below floor fills and objects: on the GPU, one full-map pass blends the slot textures from the texture array by a weight texture; when baking, the same is done on the CPU ([0027](0027-cpu-baking-and-exporters.md)).

## Consequences
- A 40 × 30 map holds 161 × 121 samples = 78 KB of weights (about 104 KB base64 before zip compression); very large maps grow linearly.
- Four slots per map; more would need a second weight map.
- Undo stores only the changed rectangles, not whole maps.
- Resizing a map doesn't resize its terrain yet.
