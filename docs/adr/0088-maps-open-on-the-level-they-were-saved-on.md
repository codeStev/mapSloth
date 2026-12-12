# 0088. Maps open on the level they were saved on

- Status: Accepted
- Date: 2026-12-12

## Context and problem statement

A map with several levels keeps their art in `levels`, bottom first (ADR-0032). Reading it made the first level the current one, so a map with a cellar always opened in the cellar, whatever level it was saved on. The file didn't say which level was being worked on.

## Decision

- Maps with `levels` get a top-level **`currentLevel`**: the id of the level they were saved on (recovery copies too). Maps with one level don't need it and don't get it.
- Reading opens that level. Without `currentLevel` (older files, other tools), or if it names no level of the map, the map opens on the **ground level**: the lowest level at or above elevation 0, else the first. That is the level a Foundry export starts on (`initialLevel`) and the one a Dungeondraft import opens on.
- Switching levels doesn't make the map unsaved: the level is written with the next save.

## Consequences

- A reopened map is where it was left, and an old file opens on its ground floor instead of the cellar.
- Saving a map after only switching levels isn't asked for; closing without saving keeps the level of the last save.
- `currentLevel` is editor state in the map file: two people working on one file see the other's last level. Acceptable for now: one level id, and the map still opens without it.
