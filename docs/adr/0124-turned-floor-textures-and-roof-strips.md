# 0124. Turned floor textures and roof strips

- Status: Proposed
- Date: 2026-12-25
- Refines: [0026](0026-floor-fills-in-the-map-format.md), [0043](0043-layer-system.md) (Dungeondraft import)

## Context
Imported Dungeondraft roofs are fills whose tiles always point up the map, whatever way the ridge runs, and their ridge and edge strips are missing. The shaded side is a grey tint, but a tint turns the texture into plain shading (for colorable patterns), so a red roof is grey on that side. Planks can't be turned either.

## Considered Options
1. **Fields on the fill:** `rotation` (the texture's, not the outline's) and `shade`.
2. Roofs as an element of their own (ridge, width, texture set), drawn by renderer and bake. More to build and edit; fills and paths already do all of it but the turning.
3. Turned copies of the textures. Not possible: assets are never bundled ([0008](0008-no-asset-bundling.md)).

## Decision
Option 1.
- `Fill::rotation`: degrees clockwise around the map's origin; `Fill::shade`: 0 (as it is) to 1 (black), multiplied after the tint, so colours stay. Both are optional in the format and left out when 0.
- The Fill tool's **Turn texture** sets it for new and selected fills; selected fills also have **Shade**. MCP: `add_fill` and `edit_fill`.
- Import: one fill per side and ridge segment, its tiles' top at the ridge, shaded by how it faces the sun. `edge` and `ridge` images in the folder of the roof's tiles become closed and open paths on the Roofs layer ([0123](0123-paths-and-liquids-on-layers.md)), as wide as the image is high. A pack without them gives no strips and no warning.

## Consequences
- Imported roofs can be changed with the tools there are; moving one means moving its fills and paths.
- All strips of the Roofs layer lie above all its fills, so where roofs overlap, the lower one's strips show on the upper one.
- Hip roofs keep straight ends; the import says how many there are.
- The file names `ridge` and `edge`, and that the tiles' top is at the ridge, follow Dungeondraft's names for its roof textures (Tiles, Ridge, Edge, Hip) and were not checked against a real pack: tests use synthetic ones only.
- Maps imported before keep their grey tints.
