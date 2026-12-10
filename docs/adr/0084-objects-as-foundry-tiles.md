# 0084. Objects as Foundry tiles

- Status: Proposed (waiting for the project owner's answers to the questions below)
- Date: 2026-12-10

## Context and problem statement

Exports bake every object into the level images (ADR-0027). In play, GMs want some objects to stay objects: loot and traps hidden until found, secret details revealed during a session, furniture to move. Foundry v14 has **tiles** for this: an image document per object (`texture.src`, `x`, `y`, `width`, `height`, `rotation`, `alpha`, `hidden`, `elevation`, `levels`, `sort`, `occlusion`, `restrictions`), hidden ones visible to the GM only until revealed.

## Proposal

- **What becomes tiles — per layer:** a layer gets a setting *Send as tiles* (map format: a layer field, e.g. `vtt: "tiles"`). Objects on such layers aren't baked into the image but sent as tiles on their level. **GM layers** (ADR-0043: "only the GM sees it") are sent as *hidden* tiles by default, so their objects can be revealed in Foundry; other layers as visible tiles.
- **Tile images:** one image per asset and look (colour, tint), unrotated and unscaled (rotation, size and mirroring are tile fields), uploaded next to the scene's images (ADR-0079: in the world's scene folder, `?v=<hash>`, only new ones uploaded). Objects that are broken into pieces (`clip`, ADR-0047) stay baked: a tile can't show a clipped piece without an image of its own.
- **Staying in step:** tiles carry `flags.mapsloth.hash` like walls and lights (ADR-0073): a re-send replaces only tiles whose object changed in MapSloth and removes those of deleted objects. A tile the GM revealed or moved in Foundry keeps that state until its object is edited in MapSloth; tiles added in Foundry are never touched.
- **Order and levels:** tiles go on their object's level, sorted like the layers (`sort`), above the level image. Overhead layers stay in the foreground image (ADR-0044).
- **File export too:** the Foundry file export writes the same tiles with their images, so *Import Data* gets them as well.
- **Universal VTT** has no tiles: there, such layers stay baked into the image (the export summary says so).

## Questions for the project owner

1. Per **layer** (as proposed) or per **object** (a flag on single objects), or both?
2. GM layers as **hidden tiles by default** — yes?
3. Should a revealed or moved tile **keep its Foundry state** on re-send while its object is unchanged (as proposed), or should MapSloth always reset tiles to the map?
4. **Broken (clipped) objects** baked as proposed, or should they get their own images as tiles?
5. Should the **editor preview** show tile layers differently (e.g. a badge on the layer, hidden tiles dimmed)?

## Consequences (if accepted as proposed)

- GMs can hide and reveal map details in play without editing the scene in Foundry.
- More uploads on a first send (one image per distinct asset look on tile layers); re-sends upload only new looks.
