# Making mods

A mod adds tools, commands, export formats or map formats to MapSloth. It is a WebAssembly component written against the interface [`mapsloth:mods`](../crates/mapsloth-mods/wit/mods.wit) ([ADR-0134](adr/0134-mods-as-webassembly-components.md)). The same file runs on Linux, Windows and Android. The interface and the examples are MIT: your mod can have any licence.

## The file
A `.slothmod` is a zip with two files:

- `mod.wasm`: the component
- `mod.json`:

```json
{
  "id": "yourname.cave-maker",
  "name": "Cave maker",
  "version": "1.0.0",
  "api": 1,
  "author": "Your name",
  "description": "Digs caves.",
  "capabilities": ["read-map", "edit-map"]
}
```

`id` stays the same in every version: it is how MapSloth knows an update. Use letters, digits, `.`, `-` and `_`.

| Capability | Lets the mod use |
|---|---|
| `read-map` | `map-read`: walls, doors, lights, objects, floors, paths, notes, liquids, portals, the ground's paint, levels, the selection |
| `edit-map` | `map-edit`: adding, changing and removing them, painting the ground |
| `read-assets` | `assets`: searching the user's asset library |

`canvas` (what a tool draws, its settings, the status line) and `log` need none. Ask only for what you need: the user sees the list before installing. Nothing else can be imported, so there are no files, no network, no clock and no random numbers.

## What a mod can export
- `commands`: entries of the Mods menu that do something with the map.
- `tools`: tools with an icon, an overlay on the map and settings in the panel. Between press and release is one step to undo.
- `exporters`: get the map and a picture of each level, and return the files' bytes.
- `importers`: get a file's bytes and build the map with `map-edit`.

Positions and lengths are in grid cells, y pointing down.

## Versions of the interface
This is version 1.1. It brought liquids (`add-liquid`), painted ground (`paint-ground` for strokes, `cover-ground` for areas) and portals (`add-portal`); in the WIT file they are marked `@since(version = 1.1.0)`. Nothing was taken away: a mod built for 1.0 runs, and a mod built against 1.1 that uses none of this runs on a MapSloth with 1.0. Otherwise it is refused when installing. `"api": 1` stays the same for all of them.

## Limits
A tool has 1 second for each event; a command, import or export has 30 seconds. A mod may use 256 MB. A mod that takes more, or crashes, is stopped and its changes are taken back; the next call starts it afresh. What it logged shows under *Log* in the mod manager.

## In Rust
Look at the examples in [`mods/`](../mods): `round-room` (a tool), `cave` (a tool with more settings, which replaces what it made), `dungeon-rooms` (a tool and a command, with doors, lights and furniture looked up in the asset library), `landscape` (a command that makes a pond, paints its shore and adds a portal), `text-map` (an importer and exporter). `misbehaving` is for MapSloth's own tests, `dice` is a library for random numbers that others use.

```sh
rustup target add wasm32-unknown-unknown
cargo xtask mods        # builds all of mods/ into mods/built/*.slothmod
```

For a mod of your own, outside this repository, copy an example and the `wit` folder, then:

```sh
cargo build --release --target wasm32-unknown-unknown
wasm-tools component new target/wasm32-unknown-unknown/release/cave_maker.wasm -o mod.wasm
zip cave-maker.slothmod mod.json mod.wasm
```

(`cargo install wasm-tools`.) Other languages work too, if their tools make components without WASI.
