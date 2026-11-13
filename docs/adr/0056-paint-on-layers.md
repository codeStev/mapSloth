# 0056. Paint on layers

- Status: Proposed
- Date: 2026-11-13
- Amends: [0028](0028-painted-terrain-as-splat-map.md) (one splat map per level)

## Context
Painted terrain ([0028](0028-painted-terrain-as-splat-map.md), with transparency [0045](0045-transparent-terrain.md), any number of slots [0049](0049-any-number-of-terrain-slots.md), objects as textures [0050](0050-objects-as-terrain-textures.md) and plain colours [0051](0051-plain-colour-terrain-slots.md)) is one splat map per level, drawn below every layer. Mappers can't paint over things: blood, moss, dirt or scorch marks over a laid floor, over a road or over objects, or a soft colour wash over a room. Floors ([0026](0026-floor-fills-in-the-map-format.md)) and objects are always above the terrain. The project owner wants to choose the layer to paint on, with textures or plain colours and with transparency, "like terrain, but more flexible", and the same through MCP.

## Considered Options
1. **A splat map per layer ("paint"), drawn in the layer's place.** The terrain's model, brush, slots and colours, reused on any layer; it starts transparent.
2. **Paint strokes as objects** (each stroke a textured mesh in the object order). Fine-grained ordering, but many objects per stroke, no soft blending between slots, and a second painting model next to terrain.
3. **Move the one terrain to a chosen layer.** Simple, but only one painted surface per level, so painting over floors would lose the ground below them.

## Decision
Option 1.
- **Every layer may have paint**: a splat map like the terrain (slots of textures or plain colours, weights per sample summing to at most 255, the same brush and eraser). The level's terrain stays as the ground below all layers.
- **Where it is drawn:** above the layer's fills and below its objects. To paint over objects, paint on a layer above them. It takes the layer's visibility and opacity, and follows the layer's role in exports (e.g. on an Overhead layer it is in Foundry's foreground).
- **Transparent by default:** new paint has all weights 0; slot 1 doesn't show through other slots' see-through textures (it does on the ground, [0050](0050-objects-as-terrain-textures.md)); removing a slot removes what it painted.
- **Model:** `Scene::paints` (and `Level::paints`): one `Paint { layer, terrain }` per painted layer. Terrain commands name their `Surface` (`Ground` or `Layer(id)`). Removing a layer removes its paint in the same undo step; resizing the map resizes paint like terrain, new areas transparent.
- **File format:** the layer's optional `paint` field, in the terrain's format (`TTRPG_FORMAT_SPEC.md`).
- **Editor:** the Terrain tool's *Paint on* menu chooses the ground or a layer (remembered per map); the renderer and the CPU bake draw paint in the layer loop.
- **MCP:** `set_terrain_slot` and `paint_terrain` take an optional `layer` (by name); `remove_paint` removes a layer's paint; `get_map` lists each layer's paint slots.

## Consequences
- Paint works over floors, paths' ground and objects of lower layers, with every terrain feature, in the editor, in exports and through MCP.
- Each painted layer costs a weight map (like the terrain: about 4 samples per cell and slot) and one more full-map draw per frame.
- Older versions of MapSloth keep `paint` as an unknown layer field and don't draw it.
- Within one layer, paint is always below that layer's objects; finer ordering needs another layer.
