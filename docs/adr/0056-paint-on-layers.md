# 0056. Paint sheets on layers

- Status: Accepted (agreed with the project owner on 2026-11-13)
- Date: 2026-11-13
- Amends: [0028](0028-painted-terrain-as-splat-map.md) (one splat map per level)

## Context
Painted terrain ([0028](0028-painted-terrain-as-splat-map.md), with transparency [0045](0045-transparent-terrain.md), any number of slots [0049](0049-any-number-of-terrain-slots.md), objects as textures [0050](0050-objects-as-terrain-textures.md) and plain colours [0051](0051-plain-colour-terrain-slots.md)) is one splat map per level, drawn below every layer. Mappers can't paint over things: blood, moss, dirt or scorch marks over a laid floor, over a road or over objects, or a soft colour wash over a room. Floors ([0026](0026-floor-fills-in-the-map-format.md)) and objects are always above the terrain. The project owner wants to choose the layer to paint on, with textures or plain colours and with transparency, "like terrain, but more flexible", and the same through MCP; and to paint over specific assets where assets on the same layer overlap.

## Considered Options
1. **Paint sheets: splat maps on layers, placed in the layer's object order.** The terrain's model, brush, slots and colours, reused; a sheet lies under all the layer's objects or right above a chosen one, so it can go over one asset and under another overlapping one on the same layer.
2. **One paint per layer, below its objects** (an earlier draft of this ADR). Simple, but painting over one asset while an overlapping asset on the same layer stays on top needs extra layers; the project owner needs exactly that.
3. **Paint strokes as objects** (each stroke a textured mesh in the object order). Fine-grained ordering, but many objects per stroke, no soft blending between slots, and a second painting model next to terrain.

## Decision
Option 1.
- **Paint sheets:** a layer may hold any number of sheets. Each is a splat map like the terrain (slots of textures or plain colours, weights per sample summing to at most 255, the same brush and eraser). The level's terrain stays as the ground below all layers.
- **Where a sheet is drawn:** above the layer's fills; among the layer's objects right above its object `above` (over it and everything below it, under the objects above it), or under all of them if it has none. A sheet whose object left the layer is drawn under all of them; deleting the object moves the sheet down to the next object below it (same undo step). A sheet follows its layer's visibility, opacity and role in exports (e.g. on an Overhead layer it is in Foundry's foreground).
- **Transparent by default:** new sheets have all weights 0; slot 1 doesn't show through other slots' see-through textures (it does on the ground, [0050](0050-objects-as-terrain-textures.md)); removing a slot removes what it painted.
- **Model:** `Scene::paints` (and `Level::paints`): `Paint { id, layer, above, terrain }`. Terrain commands name their `Surface` (`Ground` or `Paint(id)`); `SetPaintCommand` adds, moves and removes sheets. Removing a layer removes its sheets in the same undo step; resizing the map resizes them like terrain, new areas transparent.
- **File format:** the layer's optional `paints` list (`id`, `above`, `terrain` in the terrain's format; `TTRPG_FORMAT_SPEC.md`).
- **Editor:** the Terrain tool's *Paint on* menu lists the ground and, per layer, its sheet under its objects and its sheets above objects (named by asset); *New sheet above selection* makes one above the selected object, *Up* and *Down* move a sheet past one object; the overlay outlines the object a sheet lies on. The renderer draws a layer's objects in segments with the sheets between them; the CPU bake does the same.
- **MCP:** `set_terrain_slot` and `paint_terrain` take `layer` (by name) and/or `above` (an object id) and make the sheet on first use; `remove_paint` removes one; `get_map` lists each layer's sheets with what they lie on.

## Consequences
- Paint goes over floors, roads and objects of lower layers and, on the same layer, between overlapping objects, with every terrain feature, in the editor, in exports and through MCP.
- Each sheet costs a weight map (like the terrain: about 4 samples per cell and slot) and one more full-map draw per frame; each sheet splits its layer's object draw call.
- A sheet is tied to its object's place in the order: moving the object up or down (PageUp/PageDown) moves the sheet with it.
- Older versions of MapSloth keep `paints` as an unknown layer field and don't draw it.
