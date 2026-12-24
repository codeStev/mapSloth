# 0122. Locked layers

- Status: Proposed
- Date: 2026-12-24
- Refines: [0043](0043-layer-system.md)

## Context
On a map with many layers, a click meant for a chair picks the rug under it or the roof over it. Hiding the other layers helps, but then they can't be seen while working.

## Considered Options
1. **The lock is part of the map and commands enforce it.**
2. The lock only filters what the Select tool picks: other tools, stamps, the inspector and the MCP server could still change a locked layer.
3. The lock is a view setting outside the map: it would be gone when the map is opened again.

## Decision
Option 1.
- `Layer::locked` (format: optional `"locked": true`) is changed like the layer's other settings, as one undo step.
- Every command that adds, changes or removes an object, fill or paint sheet on a locked layer, moves one onto or off it, or removes the layer fails with `CommandError::LayerLocked`, which names the layer. So no tool, plugin or MCP call can go around it.
- Picking (clicks, rubber band, *Select all* and the like) passes over locked layers, so a click reaches what lies below. Locking deselects what is on the layer.
- The layer itself can still be renamed, reordered, shown, hidden and faded, and it is drawn, snapped to, exported and printed as before. Resizing the map and removing a level affect locked layers too.

## Consequences
- Undo and redo need no exception: history is walked in order, so each step meets the lock as it was when the step was made.
- A new command that touches a layer's content must call the same check.
- Placing something while a locked layer is the target is refused with a message, not redirected to another layer.
- Walls, lights, notes and portals belong to levels, not layers, and can't be locked.
