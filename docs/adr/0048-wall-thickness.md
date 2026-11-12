# 0048. Wall thickness

- Status: Accepted
- Date: 2026-11-12
- Amends: [0042](0042-wall-art.md) (how thick wall art is drawn)

## Context
Wall art is drawn as thick as its wall texture is high at 256 px per cell ([0042](0042-wall-art.md)). Packs ship few heights per texture, so walls come out too thick for narrow houses or too thin for fortresses, and there is no way to change it short of picking another texture.

## Decision
- A wall may carry its own **thickness** in grid units (optional `thickness` on walls in the file). Without one it is drawn as thick as its texture is high, as before.
- The texture keeps its proportions: along the wall it repeats every `thickness × width / height` (path geometry), so a thinner wall shows a smaller copy of the texture, not a squeezed one. Free ends grow by half the thickness, as before.
- The Wall tool has a Thickness slider for new walls and the selected wall (one undo step per drag) and a button back to the texture's thickness; MCP `draw_wall` and `edit_wall` take `thickness`.

## Consequences
- Walls look right at any scale without new textures; exports follow (the bake draws wall art).
- Readers that don't know `thickness` keep it (unknown fields are kept) and draw the texture's thickness.
