# 0140. Liquids, painted ground and portals for mods

- Status: Proposed
- Date: 2027-01-01
- Extends: [0134](0134-mods-as-webassembly-components.md)

## Context
Mods couldn't put down water, paint the ground or make portals: 1.0 of the interface left them out. Generators need them (a sewer, a garden, stairs between levels). The interface may only grow within 1.x, so what is added now stays, and mods built for 1.0 must run on.

## Considered Options
**How the ground is painted:**
1. **A mod names what to paint with (a texture or a colour) and where (a stroke or an outline); MapSloth looks after the slots.**
2. Slots and brush dabs as in the Terrain tool: a mod has to find a free slot first, and many dabs mean many calls and undo data.
3. The raw weights: the map's sample grid would become part of the interface.

**How liquids are put down:**
1. **As areas: a shore with islands.**
2. As brush strokes, as in the Liquid tool: a pool with straight sides can't be made.

**How a mod that needs 1.1 is told from one that runs on 1.0:**
1. **By what it imports**, as WebAssembly components do; each addition in the WIT file says `@since`.
2. A new `api` number in the manifest: MapSloth 0.2 would refuse mods that use nothing new.

## Decision
The first option each time. The package is `mapsloth:mods@1.1.0`:
- `map-edit`: `add-liquid`, `paint-ground` (a stroke), `cover-ground` (an area), `add-portal`; `remove` also takes liquids and portals.
- `map-read`: `liquids`, `ground-at` (the paints at a place), `portals`.
- Ground nobody painted stays see-through: a mod that paints a trail doesn't cover the map. An area or a stroke is one change of the map, worked out in `application::ground`.
- A portal's ends may be on any level, and have an image (stairs). Links to other maps can be read but only made by the user, since they name files.
- The capabilities stay as they are: `read-map` and `edit-map` always stood for the whole map.
- A mod that needs something this MapSloth doesn't have is refused with "it needs a newer version of MapSloth"; a newer one that only uses what is here runs.

## Consequences
- Mods built for 1.0 run unchanged (a test keeps one).
- Builds before this one refuse a mod that uses the additions, but with the runtime's technical message.
- Not in yet: paint sheets on layers, a liquid's flow, a portal's change of elevation, prefabs.
- The example mod *Landscape* makes a pond with all three.
