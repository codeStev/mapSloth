# 0034. Prefabs as small scenes in the map format

- Status: Accepted (accepted by the project owner on 2026-11-13, after it had been implemented)
- Date: 2026-11-10

## Context
Maps repeat groups of objects: a table with chairs, a shelf with clutter, a torch with its light. Dungeondraft has prefabs; the roadmap lists prefabs/stamps for v0.3. They need a storage format and a way to place copies.

## Decision
- A **prefab is a `Scene`**: the selected objects (with appearance and layer kind) and an explicitly selected light, positioned around the origin (lights merely lying near the objects are not taken along: they were caught by accident), with the source map's grid. No new domain type and no new file format: prefabs are stored in the **map file format** as `<scene id>.slothprefab` (ADR-0020 mapping, so unknown fields survive).
- New driven port **`PrefabStore`** (`save`, `list`, `load`, `remove`) in the application; adapter **`FilePrefabStore`** in `mapsloth-adapter-file`, keeping one file per prefab in `<data dir>/prefabs`.
- Use cases in `application::prefabs`: `capture` (selection → prefab) and `stamp` (copy with new ids at a point, turned clockwise, on the current level) as **one composite command**, so one undo step. Objects of the *Objects* kind go on the target layer; other kinds (Overhead, GM, Floor) on the map's first layer of that kind.
- UI: the **Stamp tool (K)** with a Prefabs panel (save selection, pick, turn by 90°, delete).

## Consequences
- Prefabs reference assets by hash like maps (ADR-0008): stamping a prefab whose packs aren't imported shows placeholders.
- Walls, doors, fills and paths aren't part of prefabs yet (the selection holds only objects); the format already allows them, so adding them later doesn't change files.
- Sharing prefabs is copying `.slothprefab` files; a library-level index isn't needed until there are many.
