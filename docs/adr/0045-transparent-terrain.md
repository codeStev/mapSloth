# 0045. Transparent terrain

- Status: Proposed
- Date: 2026-11-12
- Amends: [0028](0028-painted-terrain-as-splat-map.md) (weights add up to 255)

## Context
A level's terrain covers the whole map ([0028](0028-painted-terrain-as-splat-map.md)): every weight sample adds up to 255, so wherever terrain exists it is opaque. Upper levels of multi-level maps must be transparent where they have no floor, so the levels below show through in VTTs ([0044](0044-foundry-scene-levels-in-full.md)). Imported or painted upper levels often carry terrain, and maps want partly see-through ground on purpose (clouds around a tower top, mist, a glass floor). The renderer and the bake already add the slots' colors up by weight without normalizing, so samples summing to less than 255 already draw partly transparent; Dungeondraft splats imported as they are can do so too.

## Decision
- The weights of a sample may add up to **less than 255**; the sum is the terrain's coverage there (255 opaque, 0 transparent). Painting a slot moves the weights towards that slot and the sum towards 255; **erasing** lowers all weights of a sample alike. A slot without a texture contributes nothing.
- A level's terrain can be **removed** as a whole (no terrain: transparent everywhere it isn't otherwise drawn). New levels start without terrain.
- The file format is unchanged; only the "summing to 255" rule becomes "summing to at most 255".

## Consequences
- The Terrain tool gets an eraser (soft, with the brush strength, so partial transparency is possible) and a button to remove the level's terrain; MCP gets the same.
- Exports keep the transparency on levels baked transparent (upper levels in Foundry); opaque bakes (ground, underground, Universal VTT, PNG) show the background color there.
- Readers that normalize weights would draw erased areas opaque; ours never did.
