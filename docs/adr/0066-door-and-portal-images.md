# 0066. Door and portal images

- Status: Accepted (decided by the project owner on 2026-12-04)
- Date: 2026-12-04
- Amends: [0042](0042-wall-art.md) (what is drawn in a wall's gaps), [0033](0033-portals-between-levels.md) (portals), [0027](0027-cpu-baking-and-exporters.md) (what exporters take along)

## Context
Walls are drawn with a texture (ADR-0042) and cut at doors, but the gap stays empty: a door is only an editor mark. Dungeondraft maps carry door images; the import turns them into separate placed objects that don't follow the door. Stairs, ladders and trapdoors (portals) have no picture either. The format spec already plans door images (`assets: {closed, open}`).

Foundry VTT's own code (v14.368: `common/documents/wall.mjs`, `client/canvas/placeables/wall.mjs`, `client/canvas/containers/elements/door-mesh.mjs`) shows what a VTT does with door images: a wall has `animation: {type, texture, double, flip, direction, duration, strength}` (since v13); a door with `type` and `texture` gets a `DoorMesh` in the primary canvas group (drawn for every user), the one texture stretched along the wall segment and animated open (`swing`, `slide`, `ascend`, `descend`, `swivel`; `double` splits it into two leaves). There is no separate open image. Universal VTT has no door images.

## Decision
- **A door has one optional image** (how it looks closed) and an **animation**: a type (swing, slide, ascend, descend, swivel; default swing) and whether it is a double door. Format: the door's `assets.closed` (the spec's field) and `animation: {"type", "double"}`; an open image is not modelled (no VTT takes one).
- **Drawn in the gap:** the editor and the bake draw the image in the door's span, turned along the wall and stretched to the span's length; as high as the image's own size in cells (like wall art without its own thickness), centred on the wall line, with the wall art, below Overhead.
- **Foundry:** a door with an image is exported as an animated door: `animation.type`, `animation.texture` (the image written into the export's folder next to the scene images), `animation.double`; its image is left out of the background. Other animation settings keep Foundry's defaults (set them in Foundry).
- **Universal VTT and image export:** door images are baked into the image, closed.
- **Portals:** each end (the entrance and a target on this map) may have an image, drawn filling its area, turned by its facing, on its level; baked into every export (VTTs have no portal images). Format: the anchor's `asset`.
- **Dungeondraft import:** a portal's texture in a wall becomes the door's image instead of a placed object.
- **Tools:** the Door tool takes an image (a library click fills it, category *door*/*portal*), the animation type and Double door, for new doors and in *Selected door*; the Portal tool an image for the entrance and the target.

## Consequences
- Doors open visibly in Foundry instead of a painted door staying in the background.
- Exports write door images as files; the Foundry exporter knows which doors it takes along as meshes (`Exporter::vtt_data`'s doors) and bakes the rest.
- MCP's door and portal tools can take the image later.
