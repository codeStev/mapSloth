# 0050. Objects as terrain textures

- Status: Proposed
- Date: 2026-11-12
- Amends: [0028](0028-painted-terrain-as-splat-map.md) (how slots are blended)

## Context
Terrain slots tile their texture ([0028](0028-painted-terrain-as-splat-map.md), [0049](0049-any-number-of-terrain-slots.md)). Terrain textures fill their image and are opaque, but users want ordinary assets as ground too (fallen leaves, pebbles, rubble). Those have a transparent border, so they tile as a grid with gaps, and see-through parts: painting such a slot moves the weight away from the slots below, so the see-through parts show nothing (holes to the background).

## Decision
- A slot texture is tiled from its **visible part**: the bounding box of pixels with alpha of at least 24/255 (`terrain::visible_part`). Its tile size shrinks with it, so proportions stay. Terrain textures, being visible everywhere, are unchanged.
- Where a slot other than the first has a **see-through texture**, the **base slot (slot 1) shows through**: the weight a slot loses to its texture's transparency is filled with the base texture. The base slot's own transparency is kept, so see-through levels ([0045](0045-transparent-terrain.md)) stay possible.
- Editor (terrain shader) and bake blend the same way.

## Consequences
- Leaves, pebbles and similar assets paint as ground cover on top of the base; no new slot type or file field.
- Existing maps whose upper slots use partly transparent textures now show the base under them instead of the background.
- What shows through is always the base slot, not whatever slot was painted there before.
