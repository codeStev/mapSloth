# 0030. Paths in the map format

- Status: Accepted (accepted by the project owner on 2026-11-13, after it had been implemented)
- Date: 2026-11-10

## Context
v0.2 adds paths: roads, trails and similar strips drawn with a texture that runs along a line (Dungeondraft's path tool, with its `paths` texture category). The spec mentions path styles but defines no element for placed paths.

## Decision
- A new top-level `paths` array in `map.json`, in draw order: `{ "id", "points": [[x,y], …], "width", "texture": "sha256-…", "closed": false, "smooth": true, "fade": 0.3 }`, grid units like everything else. Unknown fields are kept.
- The texture's x axis runs along the path and repeats; one repetition keeps the texture's aspect ratio at the path's width. `fade` softens the edges (fraction of the half width).
- Smooth paths are Catmull–Rom curves through the points. The geometry (centerline, mitered strip, nearest point) lives in `mapsloth-application::paths` and is shared by the GPU renderer and the CPU bake ([0027](0027-cpu-baking-and-exporters.md)), so screen and export match.
- Paths are drawn above terrain and fills, below liquids and objects.

## Consequences
- Paths are editable after drawing (move points, delete), not baked into terrain.
- Very sharp turns with wide paths get limited miters and can look pinched; curves avoid that.
- `fluids` and `paths` stay separate concepts: a river is a liquid, its banks can be paths.
