# 0049. Any number of terrain slots

- Status: Accepted
- Date: 2026-11-12
- Amends: [0028](0028-painted-terrain-as-splat-map.md) (four texture slots)

## Context
Painted terrain has four texture slots ([0028](0028-painted-terrain-as-splat-map.md)). Real maps mix more ground types (grass, dirt, mud, gravel, sand, snow, …), and Dungeondraft maps carry eight (`splat` and `splat2`), of which the import kept four. The file format already stores one weight byte per slot per sample.

## Decision
- A terrain has **one or more slots, up to 32**; its weights hold one byte per slot per sample (`slots.len()` bytes; `scales` one per slot). Files of earlier versions (four slots) read unchanged.
- Slots are **added** at the end (no paint yet) and **removed** anywhere; what was painted with a removed slot goes to the first remaining slot, so the ground doesn't turn transparent. A new terrain starts with one slot.
- The renderer uploads the weights four slots per RGBA layer of a texture array and loops over the slots (32 is the shader's limit); the bake blends any number.
- The Terrain tool lists the slots like the Scatter tool's assets (drop on *New slot* adds one, × removes); MCP `set_terrain_slot` adds one past the last and removes with `remove`. The Dungeondraft import keeps all eight slots.

## Consequences
- Any number of ground types per level; Dungeondraft terrain comes over complete.
- More slots cost one weight byte per sample each in the file and one texture layer per four slots on the GPU.
- Readers of older versions expect four bytes per sample and reject terrain with another slot count.
