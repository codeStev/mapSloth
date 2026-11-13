# 0026. Floor fills in the map format

- Status: Accepted (accepted by the project owner on 2026-11-13, after it had been implemented)
- Date: 2026-11-10

## Context
M3 needs floors: areas of the map covered with a repeating texture from a pack (stone tiles, wooden planks, grass), so maps aren't empty. `TTRPG_FORMAT_SPEC.md` has polygons only for fluids, and no element for textured ground. Dungeondraft distinguishes tile-based floors from painted terrain. Painted, blended terrain is M6 and will need a different model (splat maps).

## Decision
- A new top-level `fills` array in `map.json`, in draw order:
  `{ "id", "layer", "polygon": [[x,y], …], "texture": "sha256-…", "scale": 1.0, "tint": "#rrggbb" }`.
  Polygons are in grid units and closed implicitly. `texture` is a content hash like object assets ([0008](0008-no-asset-bundling.md)). `scale` 1.0 repeats the texture at its native size (256 px per cell). `tint` is optional.
- Fills live on **raster** layers only and are drawn below all objects; the grid is drawn above fills and below objects.
- Unknown fields (e.g. future `holes`, edge styles) are kept losslessly in `extra`/`Opaque` ([0020](0020-file-format-libraries.md)). `holes` are reserved in the spec but not edited or rendered yet.
- Domain: `Fill` with `AddFillCommand`/`RemoveFillCommand` (one undo step each, [0006](0006-command-based-editing.md)). The renderer triangulates polygons by ear clipping and tiles the texture per pixel from the shared texture array.
- `fills` is omitted from the file when empty, so files without fills don't change.

## Consequences
- Older readers keep fills untouched via their own lossless `extra` handling; no schema major bump is needed (additive field).
- Exporters (M5) bake fills into the background image like everything else.
- Fill textures share the 512 px texture slots with objects, so large tileable textures (often 1024–2048 px) are shown downscaled until fills get larger slots or their own texture path.
- Terrain painting (M6) stays a separate concept, not an extension of fills.
