# 0076. A scene tree in the send dialog, updating any scene, one-click update

- Status: Accepted
- Date: 2026-12-09
- Amends: [0075](0075-scene-folders-when-sending.md) (its folder list in the dialog)

## Context and problem statement

With ADR-0075 the send dialog lists a world's folders, but not the scenes in them, so the GM can't see where things are. Two more wishes from the project owner (2026-12-09): updating any scene with a changed map (e.g. one imported by hand from a file export, or a scene of another map), and updating easily, without the dialog every time.

The relay's `/structure` lists scenes too (top-level ones under `entities.scenes`, the others in their folder's `entities`). Probing showed that `POST /create` with `override` resets what its data leaves out (folder, permissions, navigation, other modules' flags), while it merges embedded documents by id.

## Decision

- **Where tree:** the dialog shows the world's scene folders with their scenes (`VttLink::structure`: `VttFolder`s and `VttScene`s), the top level first. Picking a **folder** sends the map's scene into it (creating or moving it); picking the **top level** creates the scene there or leaves the map's scene where it is; picking a **scene** updates that scene. A line under the tree says what *Send* will do. The map's scene is marked *this map* and picked by default, else the folder used last. *New folder…* creates one inside the picked folder (or the picked scene's folder).
- **Any scene:** `send` takes a `Destination` (world, scene id, folder, files); the scene data is written under that id (`_id` and teleport destinations retargeted). `VttLink::scene_state` tells `Missing`, `Sent` (MapSloth's flag) and `Other`. Updating a scene MapSloth didn't send replaces all its walls, lights, regions and levels (none are marked as ours); tokens, notes, tiles and drawings stay. The dialog asks first, with a warning.
- **The map remembers its scene:** after a confirmed send the link settings keep, per world, which scene the map (by its own scene id) went to (`scene.<world>.<id>`); the next send and *Update in Foundry* go there. `VttTarget` (ADR-0074) carries it, so MCP's `send_map` updates the same scene (a scene MapSloth didn't make only with `update: true`).
- **One-click update:** *File › Update in Foundry VTT* (Ctrl+Shift+U, also in the palette) sends the map again to the world and scene it went to last, at the current resolution, without the dialog and without asking (it is the map's own scene); only a scene MapSloth didn't send is asked about. Without a world picked yet it opens the dialog.
- **Updates keep the scene's own settings:** before an `override` the scene's top-level fields from the VTT that MapSloth doesn't write (permissions, navigation, …) and other modules' flags are copied into the data; its folder is set again afterwards unless one was picked.

## Consequences

- The GM sees the world's structure while sending and can put a map anywhere or onto an old scene.
- Re-sending is one key press.
- A scene once replaced by a map is MapSloth's from then on (marked), so later updates keep what is added in the VTT.
- The tree is listed again each time the dialog opens (one request).
