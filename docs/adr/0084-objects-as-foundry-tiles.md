# 0084. Objects as Foundry tiles

- Status: Accepted
- Date: 2026-12-10

## Context and problem statement

Exports bake every object into the level images (ADR-0027). In play, GMs want some objects to stay objects: loot and traps hidden until found, secret details revealed during a session, furniture to move. Foundry v14 has **tiles** for this: an image document per object (`texture.src`, `x`, `y`, `width`, `height`, `rotation`, `alpha`, `hidden`, `elevation`, `levels`, `sort`, `occlusion`, `restrictions`), hidden ones visible to the GM only until revealed.

## Decision

The project owner answered the open questions on 2026-12-10: per layer; GM layers as hidden tiles by default; a tile keeps what the GM did with it until its object changes; broken pieces stay baked; the editor marks tile layers and dims hidden tiles.

- **What becomes tiles — per layer:** `Layer::tiles`, in the map format the layer field `tiles` (absent: the kind's default, written only where it differs). **GM layers** (ADR-0043: "only the GM sees it") send their objects as tiles by default, **hidden** until the GM reveals them; other layers as visible tiles when set. **Overhead layers** stay in the foreground image (ADR-0044), whatever the setting; hidden layers send nothing. `application::tiles` decides (`sends_tiles`, `hidden`, `tiled`).
- **Tile images:** one per asset and look (`look_key`: asset, tint, mask colour), with the look applied (`bake::with_appearance`), unrotated and unscaled, as big as its largest object shows it (capped at 4096 px); position, size, rotation, mirroring (`texture.scaleX` −1) are tile fields. In Foundry: `<map>-tile-<key>` next to the scene's images (ADR-0079, `?v=<hash>`, only new ones uploaded); the file export writes them as PNG next to the JSON. Objects whose image can't be read, and **broken pieces** (`clip`, ADR-0047), stay baked.
- **Export path:** `bake::for_export` takes `DrawnByVtt { doors, tiles }` (`Exporter::drawn_by_vtt`, from `animates_doors` and the new `takes_tiles`) and returns `SeparateArt { doors, tiles, tile_images }`, passed to `Exporter::export_separate` (was `export_doors`) and `VttLink::send`.
- **Tile documents:** `x`/`y` the unrotated rectangle's corner, `width`/`height`, `rotation` (clockwise, like MapSloth), `alpha` the layer's opacity, `hidden`, `elevation` the level's floor (above the level image, below tokens), `levels` its level, `sort` the drawing order on the level.
- **Staying in step:** tiles are marked like walls and lights (`flags.mapsloth.hash`, ADR-0073), their id the content hash. A re-send removes tiles whose object changed or went and leaves **unchanged tiles out of the data it sends**, so the relay doesn't merge them over what the GM did (revealed, moved); tiles added in Foundry are never touched, also when a scene MapSloth didn't make is replaced (ADR-0077).
- **Universal VTT** has no tiles: tile layers stay baked; the export summary says where tile layers go (`VttData::tiles`).
- **Editor:** *Send as tiles (Foundry)* in the layer section (not for Overhead layers, with what it means for the layer), a badge "tiles" / "hidden tiles" in the levels and layers tree, objects that become hidden tiles drawn dimmed (`HIDDEN_TILE_ALPHA`). MCP: `add_layer`/`edit_layer` `tiles`, `get_map` lists `tiles` and `hidden_tiles`.

## Consequences

- GMs can hide and reveal map details in play without editing the scene in Foundry.
- More uploads on a first send (one image per distinct asset look on tile layers); re-sends upload only new looks.
- GM layers change behaviour: their objects used to be baked into the foreground image (seen by players); now they are hidden tiles in Foundry (and still baked for Universal VTT).
