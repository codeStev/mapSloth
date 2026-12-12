# 0070. Broken doors and breaches

- Status: Accepted
- Date: 2026-12-04

## Context and problem statement

The Break tool breaks objects into clipped pieces (ADR-0047). Maps also want broken walls (a breach blown into a dungeon wall) and broken doors and windows (a smashed door hanging in its frame). Unlike an object, a wall or door decides what blocks tokens, sight, light and sound, in the editor's previews and in every export, so breaking them must change that too.

Doors already cut gaps into the wall art and into the exported walls (ADR-0042, ADR-0066), and their state (open, closed, …) already decides whether sight and light pass.

## Decision

- **A door state `broken`** (format: door `state` `"broken"`; domain `DoorState::Broken`): an opening for good. Sight and light pass (`DoorState::is_open`), it can't be closed (`toggled` keeps it broken) until it is **repaired** (closed again). A broken window still keeps tokens out.
- **A breach is a broken opening without an image**: breaking a wall puts a broken door (kind *door*, no image) into it (`doors::breach`: a given width around a point, or a stretch along the segment). So breaches need no new element: the door machinery cuts the wall art and the exported walls, selects, resizes, removes and undoes them.
- **How it looks** (seeded by the door's id, so the same every time; in the editor and in the bake): a broken door looks kicked in (`art::door_leaves`): each leaf breaks across in two places with splintered ends (long spikes along the leaf, its grain); the part at the hinge stays, leaning in a little, the far part hangs in from its outer end, the part between is gone but for a few splinters lying inside; it isn't animated. A broken window is smashed in instead (`art::smashed`): its image cracked from a point near the middle with the object breaking of ADR-0047, the shards there fallen out and some lying on the floor inside, the rest in place (a window doesn't swing). Where wall art meets a breach (`walls::WallArt`, `breach`), its strip is cut back and crumbled to an irregular edge (layered noise on a random slant, not regular teeth), and chunks of the wall (pieces of its texture, turned) lie heaped at its foot and spread over its half of the opening, more in a longer breach.
- **Exports:** Foundry gets no wall where a door (not a window) is broken, a broken window a wall that blocks only movement (sound passes too); Universal VTT gets no portal for a broken door, only the gap in the line of sight. Broken doors with an image are baked in, not animated (`bake::animated`).
- **Tools:** the Break tool also breaks walls: a click on a door or window breaks it, a click on a wall breaks a breach *Breach width* wide (0.5–4 cells), a drag along a wall a breach as long as the drag; walls and doors are hit within a few pixels of their line, before objects, unless an object is being broken (impact points set). The Door tool's *Selected door* shows **Broken – repair it** instead of Open/Close. MCP `edit_door` takes `broken` (true breaks, false repairs).

## Consequences

- Breaking a wall or door is one undo step and can be repaired; nothing new is stored but the state.
- Older MapSloth versions refuse maps with a broken door (an unknown door state).
- A breach is listed and edited as a door (Door tool, MCP `list doors`); its marker is drawn like an open door's.
- Rubble around a breach is not generated: scatter or place it.
