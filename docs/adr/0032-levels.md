# 0032. Levels: per-level art, map-wide VTT elements with level sets

- Status: Accepted (agreed with the project owner on 2026-11-10)
- Date: 2026-11-10

## Context
Buildings have floors, and portals usually connect them (stairs, ladders). The main VTT target, Foundry v14 (no older versions needed), has native Scene Levels: each level has its own background and foreground images and an elevation range, while walls, lights and regions belong to the scene and carry a `levels` set. Dungeondraft maps also have levels. Roll20 has no levels (one page per level).

## Decision
- A map has one or more **levels** (id, name, elevation, height). **Each level owns its art**: layers, objects, fills, terrain, liquids and paths. That is what gets baked into the level's image.
- **Walls (and their doors), lights, notes and portals stay map-wide** and carry a **level set**: the levels they apply to. An empty set means every level. New elements get the current level; adding a second level first gives elements without a set the current level, so they don't appear everywhere.
- In the domain the scene holds the **current level's art in its usual fields** (tools, renderer and bake work on it unchanged); the other levels wait in `other_levels`. Switching is a command (`SwitchLevelCommand`), so undo history stays consistent across levels. Level-filtered views (`level_walls()`, …) are used for drawing, hit-testing, snapping, light and vision previews and export.
- **Format:** maps with one plain level keep the flat form (top-level `layers`, `objects`, …), so existing files don't change. Maps with several levels write a top-level `levels` array, each entry with `id`, `name`, `elevation`, `height` and its art (`layers`, `objects`, `fills`, `terrain`, `fluids`, `paths`); walls, lights, notes and portals get `levels: [ids]`.
- **Export:** one Foundry v14 scene with a level per MapSloth level (its baked image as background, level sets on walls and lights), one UVTT file per level for Roll20 and others (follow-up PR).

## Consequences
- Matches Foundry v14 one to one; Dungeondraft levels can be imported completely.
- Elements spanning floors (stair walls, light shafts) don't need copies.
- "Switch level" appears in the undo history.
- Showing the level below faded while editing upper floors is a later improvement.
