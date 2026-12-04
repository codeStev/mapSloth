# 0068. Freehand paths and smoother curves

- Status: Accepted (decided by the project owner on 2026-12-04)
- Date: 2026-12-04
- Amends: [0030](0030-paths-in-the-map-format.md) (path geometry), [0055](0055-tool-interaction-conventions.md) (Path tool)

## Context
Paths are drawn by clicking control points; a smooth path is a Catmull–Rom curve through them, cut into a fixed 8 steps per segment, and drawn as a strip of quads with mitred joins (`application::paths`, shared by renderer and bake). In bends tighter than half the path's width the strip's inner edge folds back over itself: its triangles cross, the texture is drawn twice there, crumpled, and shows as darker slivers. Long segments turn in visible corners. Drawing a winding trail point by point is also slow.

"Painting" a path could mean a freehand stroke that becomes a path or painting a texture with a brush; the latter is what paint sheets already do (ADR-0056), without a texture running along.

## Decision
- **Freehand strokes:** dragging in the Path tool draws a stroke; on release its shape is thinned to a few control points (Ramer–Douglas–Peucker, 0.15 cells, `paths::simplify`) and becomes a normal smooth path: editable, saved and exported like any path, one undo step. A stroke after clicked points continues them (finish as before). Clicked points still snap; strokes don't.
- **Continuing a path:** with a path selected (a finished path is), a click or stroke starting within reach of one of its ends (shown as dots) continues that path instead of starting a new one; finishing adds the new points to that end in one undo step (`paths::edit_path`), so a path that came out too short can be lengthened.
- **Smoother curves:** a smooth segment gets as many steps as it needs to keep each step at most 0.2 cells long and turning at most about 5° (4 to 96 steps).
- **No folding:** along each edge of the strip, a vertex that would lie behind the one before it stays where that one is, so the inner edge of a tight bend pivots on a point; the texture is drawn once there. The texture still runs along the centerline.
- No format change.

## Consequences
- Winding trails are quick to draw, and tight bends look clean in the editor and every export (same geometry).
- Smooth paths have more vertices (up to 96 per segment); straight paths are unchanged.
- Where a path's legs overlap each other (a hairpin narrower than the path), they are still drawn on top of each other, as drawn.
