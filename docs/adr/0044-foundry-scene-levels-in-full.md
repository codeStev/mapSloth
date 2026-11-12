# 0044. Foundry v14 Scene Levels in full

- Status: Proposed
- Date: 2026-11-12
- Amends: [0032](0032-levels.md) (export of levels), [0033](0033-portals-between-levels.md) (Change Level regions), [0027](0027-cpu-baking-and-exporters.md) (what a bake holds)

## Context
The Foundry export writes one scene with a level per MapSloth level (its baked image as background), level sets on walls, lights and regions, and portals as Change Level or Teleport Token regions ([0032](0032-levels.md), [0033](0033-portals-between-levels.md)). Foundry's own demo scene for v14 Scene Levels ("The Restored Keep", whose scene source is public) shows what we leave out:
- every level also has a **foreground** image drawn above tokens (roofs, canopies), and upper levels' images are **transparent** where there is no floor, so lower levels show through;
- `visibility.levels` lists which other levels a level shows (e.g. the floors below a balcony); the scene names an `initialLevel`; the scene's own background stays empty;
- stairs and ladders are Change Level regions spanning from the lower level's band into the upper one's;
- **Define Surface** regions (`placement: "top"`) mark where a floor or roof exists at the top of an elevation band; they stop movement, sight, light and sound between levels and occlude what is under them.

Our levels are baked opaque with Overhead art in the background, so tokens walk over roofs, nothing below an upper floor shows, every level is isolated, the scene may open on an underground level, and upper floors aren't floors to Foundry.

## Decision
- **Bakes split by height:** an exporter says whether it wants a level's art in one image or split ([`Exporter::split_overhead`], default: one image). Split, the **background** holds terrain, the ground layers, paths, liquids, the layers below the first Overhead/GM layer and wall art ([0042](0042-wall-art.md), [0043](0043-layer-system.md)); the **foreground** holds the layers from there on (transparent; none if empty). Levels above the ground (bottom elevation above 0) are baked transparent where nothing is drawn; the ground and underground levels stay opaque. Universal VTT and PNG keep one opaque image per level.
- **Foundry levels:** background and foreground image each; `visibility.levels` = every other level from the ground up, above and below, as in the demo (underground levels show nothing); `initialLevel` = the level at elevation 0 (else the lowest one above it); the scene's own background is empty when it has levels.
- **Stairs:** the Change Level region spans from the lower level's bottom to the upper level's top.
- **Dungeondraft levels get heights** (they have none): the level named like the ground (ground, street, …; else the first one not named like a cellar) at 0, levels named like cellars (underground, cellar, dungeon, …) below it, the others above it, each in file order; the ground is the level the imported map opens on.
- **Floors as surfaces:** for each level above another, the floor fills on its ground layers become a Define Surface region (`placement: "top"`, blocking movement, sight, light and sound, occluding) whose elevation band is the level below's, on that level and all above, as in the demo.

## Consequences
- Imported Foundry scenes behave like Foundry's own multi-level scenes: roofs above tokens, looking down from upper floors, starting on the ground.
- Surfaces follow MapSloth's floors; areas without a floor fill (e.g. a terrain-painted upper level) aren't surfaces. Whether Foundry reads them exactly like the demo has to be checked in Foundry.
- Exporters that want the split get two images per level; the bake runs the scene twice for them.
