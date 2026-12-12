# 0083. One-way and proximity walls

- Status: Accepted
- Date: 2026-12-10

## Context and problem statement

Foundry VTT walls can block from one side only (`dir`: a cliff seen from below, a one-way mirror) and can let sight and light pass depending on the source's distance (sense types *proximity* 30: passed within a threshold, e.g. a window or arrow slit to look through up close; *distance* 40: passed beyond it; `threshold` per sense in scene units). GMs set these by hand after every send. MapSloth's format reserved `oneWay` without modelling it.

## Decision

- **Model:** `Wall::one_way` (`OneWay::Left`/`Right`, `None`: both) and `Wall::proximity` (`Proximity`: `ProximityMode::Near`/`Far` and a distance in grid units, for sight and light). In the map format `oneWay` (`left`/`right`; `null` or absent: both) and `proximity` (`mode` `near`/`far`, `distance`).
- **Sides as seen on the map:** left and right are taken walking along the wall from its first point to its last, with y pointing down as the map is drawn. Foundry measures sides with `orient2d` the other way round; the export doesn't rely on either: for every wall piece it computes `dir` from a point on the blocking side, so pieces whose ends were reordered (doors, ADR-0069) stay right.
- **Foundry export:** `dir` (1/2), and for the senses the wall blocks (sight, light) the type 30 (*near*) or 40 (*far*) with `threshold` in scene units (cells × cell size). Universal VTT has neither.
- **Previews behave like Foundry:** the light and vision previews (and MCP's lit screenshots) take a wall's segments per light or viewer (`lights::blockers_from`): a one-way segment only when the source is on its blocking side, a proximity segment only when the source's distance to it doesn't pass it (Foundry's rule: the closest point of the segment).
- **Map mark:** a one-way wall shows an arrow from each segment's middle to the side it blocks from.
- **Wall tool (selected wall):** *Blocks: From both sides / From one side*, *Block from the other side*; *Sight and light: always blocked / pass up close / pass from afar* with a *Distance*. **MCP:** `edit_wall` takes `one_way`, `proximity`, `proximity_distance`; `list_elements` shows them.

## Consequences

- Cliffs, windows and arrow slits work in Foundry as drawn, and the previews show it.
- The map format's sample uses `oneWay: "left"`; `null` reads as both sides and is no longer written.
