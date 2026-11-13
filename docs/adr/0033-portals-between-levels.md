# 0033. Portals between levels and their Foundry v14 regions

- Status: Accepted (accepted by the project owner on 2026-11-13, after it had been implemented)
- Date: 2026-11-10

## Context
With levels ([ADR-0032](0032-levels.md)), stairs and ladders connect floors of one map. A portal so far had a start area on its levels and, for same-map links, a target area on the same levels. Foundry v14 moves tokens between levels in two ways: a **Change Level** region (`changeLevel`), one region on both levels whose elevation lies in the lower level's band, which keeps the token's position; and a **Teleport Token** region (`teleportToken`) that sends tokens to destination regions (by UUID), on any level.

## Decision
- A portal's same-map target area may name **its own level** (`Anchor::level`; `b.level` in the file). `None` means the portal's own level. The Portal tool takes the target's level from the level that is current when the target is dragged: draw the entrance, switch level, drag the target.
- A portal shows (and can be picked) on the levels of its start and of its target. Removing a level unlinks portals that lead to it.
- **Foundry v14 export**: every portal becomes regions:
  - bidirectional stairs whose two areas are the same spot on two levels → **one `changeLevel` region** on both levels, elevation = the lower level's band;
  - other same-map links → two regions, the start with a `teleportToken` behavior to the target, and back if bidirectional; trigger *Interact* lets the player choose, *GM* or dormant portals export disabled;
  - links to other maps and unlinked portals → regions without behavior, with the target in `flags.mapsloth` (wired by hand in Foundry).
- Destinations are written as absolute UUIDs `Scene.<scene _id>.Region.<region _id>`, with the scene `_id` in the export. Foundry's relative-UUID syntax for sibling regions isn't documented publicly; when a scene is imported with *Import Data* into a scene with a different id, teleport destinations have to be picked again. Change Level regions don't need UUIDs.

## Consequences
- Stairs work in Foundry without setup; teleports may need re-picking after import (see above) until the relative-UUID form is verified.
- UVTT/Roll20 exports leave portals out (no equivalent; Roll20 needs the Teleport API script).
- The `b.level` field is optional, so older maps load unchanged.
