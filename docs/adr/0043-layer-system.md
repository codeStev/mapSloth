# 0043. A full layer system

- Status: Accepted
- Date: 2026-11-12

## Context
Every level has four fixed layers (Floor, Objects, Overhead, GM). Objects can only go on the object layers and floor fills only on the floor; within a layer, newer objects lie on top. Users can't add layers, change their order or move things between them, so building up a scene in depth (floors over floors, rubble over rugs, roofs over everything) is hard. Dungeondraft maps have numbered layers per level ("Below Ground", "User Layer 1" … "Above Roofs") that the importer collapses into two; roofs, which lie above everything, have nowhere to go.

## Considered Options
- **Free layers holding any art, drawn strictly in order:** each layer draws its floor fills, then its objects; layers are added, renamed, removed, reordered, hidden and faded per level.
- **More fixed layers:** cheaper, but still can't express a Dungeondraft map or a user's own ordering.
- **A z-value per object** (like Dungeondraft's layer numbers): ordering without names or visibility per group.

## Decision
- A level's layers (`Scene::layers`, already in the format) are the draw order, bottom first. **Any layer holds objects and floor fills**; the layer kind becomes a role: *Floor* (raster) layers are where new fills go by default, *Objects* where new objects go by default, *Overhead* and *GM* as before.
- **Draw order** (editor and bake alike): terrain; the floor layers at the bottom of the list (the leading run of Floor-kind layers), each with its fills and objects; then paths, liquids and the grid; then the remaining layers in order, each fills then objects; wall art ([0042](0042-wall-art.md)) just below the first Overhead or GM layer.
- **Editing** (commands, one undo step each): add a layer above another, rename, change kind, opacity and visibility, move it up or down, remove it (its content moves to the layer below, or above for the bottom layer; the last layer can't go). The selection (objects and a selected fill) can be moved to another layer.
- **Tools:** placing tools use the target layer chosen in the layer panel; the Fill tool has its own layer menu (default: the first Floor layer), so roofs or overhead floors can be filled on upper layers.
- **Dungeondraft import:** each level's Dungeondraft layers become MapSloth layers in their numeric order with their names (below 0: Floor kind; 700 and above: Overhead), objects and patterns go to their layer, and roofs become fills on a *Roofs* layer between "Above Walls" and "Above Roofs".

## Consequences
- The renderer and the bake draw per layer (a draw call pair per layer instead of one for all fills and one for all objects).
- Old maps load unchanged; they just gain the freedom.
- Paths, terrain and liquids stay ground-level (not on layers) for now.
