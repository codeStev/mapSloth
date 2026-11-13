# 0052. Looking down and standing on upper levels

- Status: Proposed
- Date: 2026-11-13
- Amends: [0044](0044-foundry-scene-levels-in-full.md) (level visibility, transparent bakes, surfaces), [0046](0046-levels-below-as-a-baked-underlay.md) (which levels the editor shows below)

## Context
The Foundry export copied the visibility of Foundry's demo scene: every level from the ground up shows all the others, above and below ([0044](0044-foundry-scene-levels-in-full.md)). On a map with a Roofs level, the roofs then appear over the ground floor. Underground levels showed nothing, so a pit from one cellar into a deeper one couldn't be seen. Surfaces came only from floor fills, so roofs placed as objects were no surface, and nothing kept tokens on a level: on Roofs they could walk into the air between the houses (Foundry levels have no gravity; Define Surface only separates levels).

## Decision
- **Looking down, never across the ground:** a level shows the levels below it on its own side of the ground (floor at 0 or above, or below 0) — Roofs shows Ground, Ground shows no cellar, a cellar shows the deeper ones; no level shows the ones above (`levels::looks_down_on`). The same rule drives Foundry `visibility.levels` and the editor's *Levels below* underlay.
- **Opaque bases:** the lowest level on each side of the ground (the ground, the deepest cellar) is baked opaque; every other level is see-through where nothing is drawn, below ground too.
- **Standing on what is drawn:** on a level above another (on its side), the drawn parts of its bake — floors, roofs placed as objects, any art — are traced (`bake::drawn_shapes`, marching squares on the alpha, specks under a quarter cell dropped) and become a Define Surface region over the band below, as before for floor fills.
- **Edges hold tokens:** the edges of those shapes become walls that block only movement (not sight, light or sound), on that level. Getting up and down stays a portal (ladder, stairs) placed by the user.
- The scene data carries `_stats.coreVersion` (the Foundry version it is written for) and no scene `background`, so Foundry v14 imports it without migrating it as a pre-levels scene.

## Consequences
- Roofs on their own level stay off the ground floor, can be walked on, and hold tokens; players still see down onto the street.
- Upper levels need their terrain removed (or erased) where there is no floor, or everything counts as walkable.
- Jumping between separate roofs needs a portal or the GM; edge walls follow the traced outline, so they are as exact as the bake's resolution.
- Differs from Foundry's demo, which shows levels above too; to be checked in play.
