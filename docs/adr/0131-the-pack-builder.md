# 0131. The pack builder

- Status: Proposed
- Date: 2026-12-25
- Extends: [0023](0023-asset-store-indexes-packs-in-place.md), [0031](0031-pack-reading-wishes-are-informational.md)

## Context
Own images come into MapSloth as folders, without a name, tags or a licence, and can't be handed on. The format spec has `.slothpack` for that, but nothing wrote or read it. Many people also use Dungeondraft, which has a pack format of its own that MapSloth already reads.

## Considered Options
1. **A builder in the app, writing both formats from one draft.**
2. A command-line tool: smaller, but not for the people who draw assets, and not on tablets.
3. Only `.dungeondraft_pack`: one format less, but it has no licence, no categories beyond its folders and no room for later typed styles.

For reading a `.slothpack`: unpack it into the store, or **index it in place** like the other packs (0023).

## Decision
Option 1, and packs are indexed in place.
- **Where it lives:** the `PackBuilder` port (`application::pack_builder`: draft, images found, open, write, picture), implemented by `FilePackBuilder` in `mapsloth-adapter-assets`. The session holds the open draft and what is picked; both UIs show it.
- **The `.slothpack` is the working file.** It is opened again to go on; there is no separate project format.
- **Images are stored in the zip uncompressed.** They are compressed formats already, and this way an image is a range of the file, read in place and over a network share like one of a Dungeondraft pack. A pack with compressed images is refused with a message.
- **`mapsloth-adapter-assets` may use `sloth-format`:** the pack's DTOs belong to the suite's format crate. Until now only `mapsloth-adapter-file` used it (`hexagonal.adl`).
- **Marks as tags:** *Colorable* and *Wall Mounted* are ordinary tags, as MapSloth's import already treats them, so both formats carry them.
- **Dungeondraft's format:** a Godot PCK archive with the textures by category, the tags and tag sets of objects, and a data file per wall. It has no place for the licence.
- **The licence informs.** What a pack allows is written into it and enforced by nobody here: MapSloth never puts pack images into shared files as they are, it always bakes them.

## Consequences
- A pack can be made, imported and gone on with on every platform; on Android it reads images from and writes to `Documents/MapSloth`.
- Editing a pack rewrites the whole file, which takes a while for large ones; it runs in the background.
- The Dungeondraft output is tested by reading it back with our importer. It has not been opened in Dungeondraft itself yet.
- Typed styles (door sets, light presets, terrain blends), previews and a version history stay open; readers ignore what they don't know.
