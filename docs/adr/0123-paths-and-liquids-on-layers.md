# 0123. Paths and liquids on layers

- Status: Proposed
- Date: 2026-12-24
- Refines: [0043](0043-layer-system.md) (paths and liquids stayed on the ground "for now"), [0030](0030-paths-in-the-map-format.md)

## Context
Paths lie above the leading Floor layers, liquids above all paths. So a road can't cross a river, a carpet runner can't lie on a floor of an upper layer, and a roof can't have a pool or a gutter.

## Considered Options
1. **An optional layer:** none means the ground, as today.
2. Every path and liquid is on a layer; old maps are changed on loading. Their place, between the last Floor layer and the grid, is no layer, so a new layer would have to be made in every map and level.
3. Order numbers for each path and liquid, besides the layers: a second ordering to understand.

## Decision
Option 1.
- `Path::layer` and `Fluid::layer` are `Option<LayerId>` (format: optional `"layer"`). `None` draws them where they were always drawn; existing maps look the same.
- On a layer they are drawn above its floors and below its objects and paint: paths first, then liquids. They follow the layer's visibility, opacity, lock and side of a split Foundry export.
- The Path and Liquid tools have a *Layer* menu (the ground is the default); a selected path can be moved with its own menu or *Move selection here*. The Liquid tool paints and erases on the chosen layer only; liquids of a kind on different layers stay separate areas.
- Paths join into one only on the same layer. Removing a layer moves its paths and liquids to the layer below, moving to another level keeps the layer by name.
- A file naming a layer that isn't there puts the path or liquid on the ground.
- MCP: `draw_path`, `edit_path` and `paint_liquid` take `layer` (a name or "ground"), `move_to_layer` takes `paths`.

## Consequences
- The renderer keeps a path buffer per layer and a liquid mask for each layer that has liquids; each such mask is one more full-map draw per frame.
- Liquids on a hidden layer send no region to Foundry.
- Older versions of MapSloth keep the field but draw everything on the ground.
- Dungeondraft paths, which name a layer, can be imported without losing their place; the import doesn't read paths yet.
