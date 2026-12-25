# TTRPG Data Format Spec — Maps & Asset Packs

License: [MIT](LICENSE-MIT) (ADR-0057), so any tool may read and write the format; the MapSloth app itself is GPL.

Context: one shared, engine-agnostic format for native Rust TTRPG tools. Export targets (Foundry VTT, Roll20, AlchemyVTT, Universal VTT) are derived from it. This document covers only the data format: map files and asset packs.

## Global principles
- **Semantics, not rendering.** Store what something *is* (a wall that blocks sight, a river with flow), not how one engine draws it. Engine-specific data is derived at export time or stored under `extensions`.
- **Modeled after glTF:** a JSON manifest, binary blobs alongside it, namespaced extensions.
- **Coordinates in grid units (float), never pixels.** Pixels only exist inside exporters.
- **Stable UUIDs** on every object (used for diffing and for re-exports that update instead of duplicating).
- **Content-addressed assets:** files are named and referenced by SHA-256 hash (`sha256-<hex>`).
- **Versioned:** every file has a `schemaVersion`. Readers migrate older versions forward step by step.
- **Lossless round-trips:** readers preserve unknown fields and unknown `extensions` on save.
- **Extension namespaces:** reverse-domain or target name (`foundry`, `roll20`, `com.example.weather`). Core readers must never fail on unknown extensions.

---

## 1. Map file (`.mapx`)
A zip container:
```
map.json                      # manifest + scene graph
assets/sha256-<hash>.<ext>    # embedded assets (portable mode only)
cache/render-<ppi>.webp       # optional baked previews (may be regenerated)
```

### Asset reference modes
- **Project mode:** `map.json` only references assets by hash plus source pack ID/version. The recipient must own the packs.
- **Portable mode:** the assets are embedded in `assets/`, only if each asset's license allows it. Otherwise they get baked into raster layers.

### `map.json` top level
```json
{
  "schemaVersion": "1.0.0",
  "id": "uuid",
  "name": "Sunken Temple",
  "grid": { "type": "square|hex-row|hex-col|none", "cellSize": 5, "unit": "ft",
            "origin": [0, 0] },
  "bounds": { "width": 40, "height": 30 },
  "assetRefs": [ { "hash": "sha256-…", "pack": "pack-id", "packVersion": "1.2.0" } ],
  "layers": [], "objects": [], "walls": [], "doors": [], "portals": [],
  "lights": [], "fluids": [], "notes": [],
  "ambient": { "darkness": 0.0, "color": "#000000" },
  "states": {}, "triggers": [],
  "extensions": {}
}
```
`bounds` is in grid units. `grid.cellSize` + `unit` give the real-world scale.

### Layers
```json
{ "id": "uuid", "name": "Floor", "kind": "raster|vector|objects|overhead|gm",
  "elevation": 0, "blend": "normal", "visible": true, "opacity": 1.0 }
```
Ordered list = draw order. `overhead` = rendered above tokens, `gm` = GM-only.
Optional `"tiles": true | false`: the layer's objects go to VTTs that have tiles (Foundry) as tiles of their own instead of into the baked image (ADR-0084); `gm` layers' tiles are hidden until revealed. Absent: `true` for `gm` layers, else `false`; `overhead` layers stay in the image either way. Formats without tiles bake them.
A `paths` or `fluids` entry may name its `"layer"` (a layer id; ADR-0123): it is then drawn on that layer, above the layer's fills and below its objects (paths, then fluids), with its visibility and opacity. Absent: on the ground, above the leading `raster` layers and below the grid.
Optional `"locked": true` (ADR-0122): the editor doesn't pick or change what is on the layer; it is drawn and exported as ever. Absent: `false`.

### Objects (placed assets)
```json
{ "id": "uuid", "layer": "layer-id", "asset": "sha256-…",
  "pos": [5.5, 3.0], "rotation": 90, "scale": [1, 1], "mirror": false,
  "tint": "#ffffff", "colorMask": { "primary": "#3a5f2b" } }
```
Optional `"clip": [[u, v], …]` shows only part of the asset (a broken piece, ADR-0047): a polygon in the asset image's coordinates (0..1, x right, y down, before mirroring by the object); absent = the whole asset.

### Walls
```json
{ "id": "uuid", "points": [[3,4],[3,9],[8,9]],
  "blocks": { "move": "full", "sight": "full", "light": "full", "sound": "limited" },
  "oneWay": null | "left" | "right",
  "proximity": { "mode": "near" | "far", "distance": 2 },
  "height": [0, 10], "style": "sha256-…", "thickness": 0.3 }
```
Blocking values: `none | limited | full`. `height` = elevation range in units. `style` is the wall texture it is drawn with (ADR-0042); `thickness` how thick it is drawn, in grid units (absent: as thick as the texture is high; ADR-0048). `shadow: true` draws a soft shadow around it (absent: none; ADR-0133). `oneWay` makes the wall block only what comes from one side: `left` or `right` as seen on the map walking along it from its first point to its last (absent or `null`: both sides). `proximity` lets sight and light pass depending on how far the source is from the wall: `near` passes sources closer than `distance` (grid units; a window to look through up close), `far` passes sources farther away (it blocks only up close); ADR-0083.

### Doors
Separate objects that sit in a wall segment:
```json
{ "id": "uuid", "wall": "wall-id", "segment": 0, "span": [0.3, 0.7],
  "type": "door|secret|window|portcullis|gate",
  "state": "closed|open|locked|jammed|broken",
  "blocksWhen": { "closed": { "move": "full", "sight": "full", "sound": "limited" },
                  "open": {} },
  "swing": { "hinge": "start|end", "side": "left|right", "arc": 90 },
  "lock": { "dc": 15, "key": "free-text-or-id" },
  "assets": { "closed": "sha256-…", "open": "sha256-…" },
  "animation": { "type": "swing|slide|ascend|descend|swivel", "double": false },
  "sounds": { "preset": "woodCreaky", "open": "sha256-…", "close": "sha256-…" } }
```
`span` = fractions along the segment, so the door survives wall edits. Exporters split walls where the target needs that. `assets.closed` is the door's image, drawn in the wall's gap along the span; `animation` says how VTTs that animate doors open it (Foundry; ADR-0066). MapSloth uses only the closed image. `swing.hinge` is the end of the door its hinge is at (`start`: its lower `span` fraction; a sliding door slides towards it), `swing.side` the side it swings to, looking from the door's start to its end with y pointing down (`right` = clockwise around a hinge at the start); both default to `start`/`right`; a double door's leaves hinge at both ends and take only the side (ADR-0069). A `broken` door is an opening for good (a broken window still blocks movement); one without an image is a breach in the wall (ADR-0070). `sounds.preset` names the sound the door makes opening and closing in VTTs that play one (ADR-0081), one of `woodBasic`, `woodCreaky`, `woodHeavy`, `stoneBasic`, `stoneRocky`, `stoneSandy`, `metal`, `industrial`, `industrialCreaky`, `jail`, `jailCreaky`, `jailHeavy`, `slidingWood`, `slidingMetal`, `slidingMetalHeavy`, `slidingModern`, `magicDoor`, `magicWall`, `futuristicFast`, `futuristicHydraulic`, `futuristicForcefield` (Foundry VTT's names); none: the VTT's default.

### Portals
```json
{ "id": "uuid",
  "a": { "id": "anchor-uuid", "scene": "self", "shape": { "rect": [10,4,1,2] }, "facing": 90, "asset": "sha256-…" },
  "b": { "id": "anchor-uuid", "scene": "map-uuid", "anchor": "anchor-uuid" },
  "bidirectional": true,
  "transmits": { "tokens": true, "sight": false, "light": false, "sound": false },
  "trigger": "enter|interact|gm",
  "elevationChange": 0,
  "state": "active|dormant", "condition": "free-text" }
```
Cross-scene links point at anchor IDs, never coordinates. Stairs and ladders are portals with `elevationChange`. A same-map end on another level of the map names it: `"b": { "id": "anchor-uuid", "scene": "self", "shape": { … }, "level": "level-uuid" }` (ADR-0033); without `level` it is on the portal's own levels.

### Lights
```json
{ "id": "uuid", "pos": [5,6], "bright": 4, "dim": 8,
  "color": "#ffb060", "intensity": 0.8, "angle": 360, "rotation": 0,
  "animation": { "type": "flame", "speed": 5, "intensity": 5 },
  "elevation": 0, "state": "on" }
```
Radii are in grid units. `angle` is the beam's width in degrees (1 to 360; 360, the default, shines all around) and `rotation` where its middle points, in degrees clockwise from straight down (as Foundry VTT turns lights); when left out they are 360 and 0 (ADR-0067). `animation` says how the light moves in VTTs that animate lights (ADR-0082): `type` one of Foundry VTT's light animations (`flame` (a torch), `torch` (flickering), `pulse`, `wave`, `chroma`, `fog`, `sunburst`, `dome`, `emanation`, `hexa`, `ghost`, `energy`, `vortex`, `witchwave`, `rainbowswirl`, `radialrainbow`, `fairy`, `grid`, `starlight`, `smokepatch`, `revolving`, `siren`, `reactivepulse`), `speed` 0–10 and `intensity` 1–10 (both 5 when left out); left out or `none`: a steady light.

### Levels
Floors of a map (ADR-0032). Maps with one level keep their art at the top level. With several levels, the art moves into `levels` (bottom first) and map-wide elements (walls, lights, notes, portals) name their levels:
```json
"levels": [
  { "id": "uuid", "name": "Ground floor", "elevation": 0, "height": 10,
    "layers": [ … ], "objects": [ … ], "fills": [ … ], "terrain": { … }, "fluids": [ … ], "paths": [ … ] },
  { "id": "uuid", "name": "Upper floor", "elevation": 10, "height": 10, "layers": [ … ], "objects": [ … ] }
],
"walls": [ { "id": "uuid", "points": [ … ], "levels": ["uuid"] } ]
```
A missing or empty `levels` set on an element means every level.

With `levels`, the top-level `"currentLevel": "uuid"` names the level the map was saved on; editors open it there. When it is missing or names no level of the map, they open on the lowest level at or above elevation 0 (else the first) (ADR-0088).

### Terrain
Painted ground: tileable textures (any number of slots, up to 32) blended by a weight map over the whole map (ADR-0028, ADR-0049):
```json
"terrain": { "slots": ["sha256-…", "sha256-…", null, null], "scales": [1, 1, 1, 1],
             "samplesPerCell": 4, "width": 161, "height": 121, "weights": "<base64>" }
```
`weights` is base64 of row-major samples, one byte per slot (as many slots as `slots` lists; `scales` has one entry each; optional `colors` — `"#rrggbb"` or null per slot — paints a slot without a texture in a plain colour, ADR-0051), summing to at most 255: the sum is how much the terrain covers there (255 opaque, less partly transparent, 0 transparent; ADR-0045).

### Paint sheets
A layer may carry `paints`: sheets, each a splat map exactly like `terrain` (slots, scales, colors, weights) under `terrain`, drawn above the layer's fills and in the layer's object order right above object `above` (absent, or an object no longer on the layer: under all its objects); sheets on the same object are drawn in list order (ADR-0056). Unlike terrain a sheet starts transparent (weights 0 where nothing was painted) and slot 1 never shows through other slots' see-through textures. Readers that don't know `paints` keep it as an unknown layer field.
```json
"layers": [ { "id": "uuid", "name": "Objects", "kind": "objects",
              "paints": [ { "id": "uuid", "above": "object-uuid",
                            "terrain": { "slots": [null], "colors": ["#780000"], "scales": [1],
                                         "samplesPerCell": 4, "width": 161, "height": 121, "weights": "<base64>" } } ] } ]
```

### Paths
Roads and trails: a texture running along a (smoothed) line, in draw order (ADR-0030):
```json
{ "id": "uuid", "points": [[2,26],[12,20],[22,24]], "width": 2, "texture": "sha256-…",
  "closed": false, "smooth": true, "fade": 0.3 }
```

### Fills
Floors and ground areas covered with a repeating texture, on raster layers, in draw order (ADR-0026):
```json
{ "id": "uuid", "layer": "layer-id", "polygon": [[0,0],[12,0],[12,8],[0,8]], "holes": [],
  "texture": "sha256-…", "scale": 1.0, "tint": "#ffffff" }
```
`scale` 1.0 repeats the texture at its native size (256 px per grid cell). Optional `rotation` turns the texture (not the outline) around the map's origin, in degrees clockwise, and `shade` (0 to 1) draws it darker, multiplied after the tint (ADR-0124); both are 0 when left out. `holes` is reserved.

### Fluids
```json
{ "id": "uuid", "polygon": [[…]], "holes": [],
  "type": "water|lava|swamp|acid|custom", "depth": 1.5,
  "flow": { "dir": [1,0], "speed": 0.3 } | null,
  "gameplay": ["difficult-terrain", "swim"],
  "style": "fluid-style-id-or-hash", "level": 0 }
```
Visuals are rendered at export. `gameplay` tags map to e.g. Foundry Region behaviors.

### Keyed notes
```json
{ "id": "uuid", "key": "12", "pos": [14,7], "region": null,
  "title": "Flooded Shrine", "readAloud": "markdown", "gmNotes": "markdown",
  "handouts": ["sha256-…"], "links": ["lore:uuid"] }
```

### State model
Every stateful object (door, portal, light, fluid) has its current `state`. Named scene states plus triggers can switch several objects at once:
```json
"states": { "flooded": { "fluid-uuid": { "level": 2 }, "door-uuid": { "state": "locked" },
                         "light-uuid": { "intensity": 0.2 } } },
"triggers": [ { "id": "uuid", "name": "Flood the room", "applies": "flooded" } ]
```

### Export bookkeeping
`extensions.<target>.idMap` maps our UUIDs to target IDs (e.g. Foundry 16-char document IDs), so re-exports update existing objects.

---

## 2. Asset pack (`.mapack`)
A single zip file (creators distribute through Patreon, itch.io, DriveThru):
```
pack.json
assets/sha256-<hash>.<ext>
thumbs/sha256-<hash>.webp
preview/contact-sheet.webp, preview/example.webp   # optional
history.json                                       # optional version history
```

### `pack.json`
```json
{
  "schemaVersion": "1.0.0",
  "id": "author.pack-slug",
  "name": "Mossy Ruins", "version": "1.2.0",
  "author": { "name": "…", "url": "…" },
  "license": {
    "spdx": null, "text": "short summary", "url": "…",
    "allows": { "personalUse": true, "commercialMaps": false,
                "vttExportBaked": true, "embedInSharedFiles": false,
                "redistribution": false }
  },
  "defaultPxPerCell": 256,
  "tagSets": { "Vegetation": ["tree", "bush"] },
  "assets": [ /* asset entries */ ],
  "styles": { "walls": [], "doors": [], "lights": [], "fluids": [], "terrain": [], "paths": [] }
}
```
`license.allows` is machine-readable. A tool that would put pack images into shared files as they are must bake them instead when `embedInSharedFiles` is false.

Images (`assets/…`) are stored in the zip **uncompressed** (method *stored*): they are compressed formats already, and readers use them in place, as ranges of the file. `pack.json` may be compressed.

### Asset entry
```json
{ "hash": "sha256-…", "file": "assets/sha256-….webp", "name": "Broken Pillar",
  "category": "object|terrain|wall|path|door|portal|light|material|pattern|token",
  "tags": ["ruins", "stone"], "pxPerCell": 256, "sizeCells": [1, 2],
  "tileable": false, "colorMask": "sha256-…" | null,
  "variants": ["sha256-…"], "origin": { "path": "original/path/in/source.png" } }
```
`origin.path` is where the image lies in the pack as browsed (`textures/<folder>/<name>.<ext>`, the folders named as in a Dungeondraft pack). The tags `Colorable` and `Wall Mounted` mark images to be coloured and objects that snap to walls.

An end's `asset` is an image filling its area, turned by its `facing` (stairs, a ladder, a trapdoor; ADR-0066).

### Typed styles (assets with semantics)
- **Wall style:** texture hash, thickness, end caps, default `blocks`.
- **Door style:** closed/open textures, default `type`, default `blocksWhen`, sounds.
- **Light preset:** color, radii, animation, optional sprite.
- **Fluid style:** textures/shader parameters, shore/edge texture, default `gameplay` tags.
- **Terrain / path:** tileable texture, blend/edge settings.

### Versioning
New pack versions are additive by hash: unchanged assets keep their hash, so maps stay valid across versions. `history.json` lists added/removed hashes per version. Removed hashes stay resolvable as long as the user still has the old version.

---

## 3. Local asset store (in every app)
- Directory of `sha256-<hash>.<ext>` files plus an index database (SQLite recommended) with asset entries, tags, source pack ID/version and license.
- Dedup by hash across all packs. Re-importing a pack only adds new hashes.
- Several apps can point at the same store folder.
- Sources: `.mapack`, `.dungeondraft_pack`, plain image folders. Imported assets are never written back out as a pack unless the license allows it.

## 4. Map collection (`.slothcollection`)
The maps of a campaign in nested categories. A zip with one `collection.json`; the maps stay files of their own:
```json
{ "schemaVersion": "1.0.0", "id": "uuid", "name": "Saltmarsh",
  "maps": [ { "file": "overview.slothmap" } ],
  "categories": [ { "id": "uuid", "name": "Town",
                    "maps": [ { "file": "town/gate.slothmap" } ], "categories": [] } ] }
```
- The outermost category is the collection itself.
- `file` uses `/` and is relative to the collection's folder (`..` allowed); absolute only where no relative path exists. Each map is listed once.
- With `"packed": true` the maps are inside the zip, under the names `file` gives (always relative, no `..`, ending in `.slothmap`). An app unpacks such a file into a folder of its own and drops the flag there.
- Unknown fields are kept.

## 5. Dungeondraft mapping (import, and pack export from the Pack Builder)
- `.dungeondraft_pack` = Godot PCK archive (header, file table with offsets, data). Contains `pack.json` and textures by category (objects, terrain, walls, paths, portals, lights, materials, patterns) plus tag files. Map the categories 1:1 onto `category` and typed styles. Store the DD pack ID/version as the source.
- `.dungeondraft_map` = JSON with walls, portals/doors, lights, water and levels → convert to `.mapx` entities. Levels → layers with `elevation`.
- The Pack Builder writes both `.mapack` and `.dungeondraft_pack` from the same source data.
- Test with synthetic packs only, never with purchased ones.
