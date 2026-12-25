# 0133. Wall ends, shadows and detailed textures

- Status: Proposed
- Date: 2026-12-25
- Extends: [0042](0042-wall-art.md), [0014](0014-own-gpu-renderer-in-native-toolkit.md)

## Context
Textured walls ([0042](0042-wall-art.md)) end in a straight cut, although packs bring an end piece for most wall textures. They lie flat on the floor, while Dungeondraft's walls cast a shadow. Every new level starts with the wall settings used last anywhere. And the editor shows each texture at 512 px at most, so a wall strip of 2112 × 85 px is blurred long before the zoom limit.

## Considered Options
**End pieces:** (1) find them by name (`<name>_end` beside the texture in its pack, Dungeondraft's convention); (2) let the user pick one per wall: another slot to fill for what the pack already says.

**Shadows:** (1) a flag per wall and one fixed look; (2) offset, blur and strength per wall: more settings than Dungeondraft has, and shadows that disagree on one map.

**A look per level:** (1) new walls look like the last textured wall on their level; (2) a stored setting per level: a new format field and a dialog for what the walls already show.

**Detail:** (1) let a texture take several slots of the atlas; (2) an atlas with larger slots: four times the memory for every small object; (3) a texture of its own per wall texture: a draw call for each.

## Decision
Option 1 everywhere.
- **End pieces** are drawn at ends where no other wall goes on, as high as the wall is thick. Their left side joins the wall, so at the start of a wall they are mirrored. Joined ends are closed as before. The map stores nothing: the piece is looked up (`AssetLibrary::wall_end`), and without the pack the end is a straight cut.
- **Shadows** (`shadow` in the format) reach 0.3 cells beyond the wall and fade out. They lie under all wall art; where several meet, the darkest counts in the bake. A closed wall's shadow goes around without ends.
- **The level's look** counts until the user chooses texture, thickness or shadow on that level.
- **Detail** is for textures that repeat over the map (walls, paths, fills, terrain): up to 2048 px on the longest side, in at most four slots. If the atlas has no room, the 512 px image is used.

## Consequences
- Exports and the editor show the same ends and shadows.
- In the editor, overlapping shadows of joined walls add up at the joint; the bake is exact.
- Detailed textures use up to four times the slots. They are loaded once and evicted like all others.
