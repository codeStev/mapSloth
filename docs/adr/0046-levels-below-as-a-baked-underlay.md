# 0046. Levels below as a baked underlay in the editor

- Status: Accepted
- Date: 2026-11-12
- Amends: [0014](0014-own-gpu-renderer-in-native-toolkit.md) (what the renderer draws), [0032](0032-levels.md) (editing levels)

## Context
The editor draws only the current level ([0032](0032-levels.md)). Upper levels are transparent where they have no floor or terrain ([0044](0044-foundry-scene-levels-in-full.md), [0045](0045-transparent-terrain.md)), and Foundry shows the levels below through them, so the editor should too. The renderer keeps GPU buffers for one level's art; holding them for several levels would double most of it. The levels below change rarely while an upper level is edited (only by switching levels or by map-wide changes to their walls).

## Decision
- The levels an upper level shows (from the ground up, below it; none for the ground and underground levels) are **baked on the CPU** with the export's bake (`application::bake::bake_below`) on a background thread, at up to 64 px per cell and 4096 px per side.
- The image reaches the renderer as an optional **underlay** in `ViewportFrame` and is drawn over the map area before the current level's terrain. A key of what it is baked from (those levels' art, their walls and doors, the map size) decides when to bake again; edits on the current level don't.
- A view toggle (**Levels below**, a setting) hides it.

## Consequences
- The editor looks like the Foundry scene; one bake per change of the levels below, none while editing the current level.
- The underlay is a picture: it isn't hit or selected, and it is coarser than the live level when zoomed in far.
- Large maps take a moment to show the levels below after switching.
