# 0051. Plain colour terrain slots

- Status: Proposed
- Date: 2026-11-13
- Amends: [0049](0049-any-number-of-terrain-slots.md) (what a slot holds)

## Context
Terrain slots hold textures ([0028](0028-painted-terrain-as-splat-map.md), [0049](0049-any-number-of-terrain-slots.md), [0050](0050-objects-as-terrain-textures.md)). Maps in a flat style (dungeon plans, schematic overland maps, blocked-out drafts) want ground painted in plain colours, which no pack ships as a texture.

## Decision
- A slot may carry a **plain colour**. It is painted where the slot has no texture; a texture in the slot wins. In the file: optional `colors` on the terrain, one `"#rrggbb"` or null per slot, written only if some slot has one.
- Colour slots blend like texture slots (weights, erasing, the base showing through a translucent colour), in the editor's terrain shader and the bake.
- In the Terrain tool, a palette colour (or the colour wheel) picked while the tool is active colours the chosen slot, or adds one on *New slot*; MCP `set_terrain_slot` takes `color`; `get_map` lists `terrain_colors`.

## Consequences
- Plain-colour ground without assets, mixed freely with textured slots.
- Readers that don't know `colors` keep it (unknown fields are kept) and draw such slots as empty.
