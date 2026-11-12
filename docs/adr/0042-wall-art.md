# 0042. Wall art: walls drawn with wall textures

- Status: Proposed
- Date: 2026-11-12

## Context
Walls are logical only: they block movement, sight and light in the editor and in VTT exports, but nothing shows them on the map. Exported maps need hand-placed wall objects to look like Dungeondraft maps. Asset packs bring wall textures (category `walls`; Forgotten Adventures alone ships hundreds): horizontal strips, e.g. 2112 × 85 px, repeated along a wall at 256 px per cell, so 85 px is a wall about a third of a cell thick. The map format already plans a `style` on walls (TTRPG_FORMAT_SPEC, "Walls"); Dungeondraft maps store a texture per wall, which the importer drops.

## Considered Options
- **The wall texture's hash as the wall's `style`, drawn as a textured strip with the geometry of paths ([0030](0030-paths-in-the-map-format.md)):** one field; the strip code exists in the renderer and the CPU bake.
- **Typed wall styles** (texture, thickness, end caps, default blocking) as separate entries: what the spec sketches for its own pack format, but no pack we read has them yet; can come later on top (a style hash may then name a typed style).
- **Wall art as placed objects** generated along the wall: many objects to keep in sync with every wall edit, door and level.

## Decision
- A wall has an optional `style`: the content hash of a wall texture (domain `Wall::style`, file `"style"`; walls without one stay invisible as before).
- **Geometry** (`walls::art`, shared by the renderer and the bake like paths): a wall becomes strips along its points, cut at its doors and at doors of walls lying on it (`doors::gaps`); free ends and ends at corners of other walls are extended by half the thickness so walls meeting at a point close. The strip is as thick as the texture is high (at 256 px per cell) and repeats the texture at its native size.
- **Drawing order:** above objects and below the Overhead layer, like Dungeondraft; baked into every export image.
- **Editing:** the Wall tool has a texture slot like the Path and Fill tools (click or drop a `walls` asset; empty = logical walls only); the Select tool changes a selected wall's texture; the Dungeondraft importer keeps each wall's texture; the MCP server draws and edits wall styles.

## Consequences
- Walls look like walls in the editor and in exports without placing objects; logical and visual walls can't drift apart.
- Pack-specific end-cap files (e.g. `*_end.png`) are not used yet; ends are square.
