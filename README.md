# MapSloth

A native battlemap editor for tabletop RPGs, built to stay fast with huge asset packs. It imports Dungeondraft packs in place (no copying), draws maps with its own GPU renderer, and exports to Foundry VTT and Universal VTT (`.dd2vtt`).

Status: pre-release (working towards v0.1). Linux and Windows are the target platforms.

## Run it
Requirements: a recent stable Rust toolchain and OpenGL 3.3 (or OpenGL ES 3.0) graphics. On Linux you also need the fontconfig and xkbcommon development packages.

```sh
cargo run --release -p mapsloth-app              # a new map
cargo run --release -p mapsloth-app my.slothmap  # open a map
```

Then import your packs with **Import packs…** (Dungeondraft `.dungeondraft_pack` files) or **Folder…** (a folder of images) in the Assets panel. Packs stay where they are; MapSloth only indexes them.

## Documentation
- [User guide](docs/user-guide.md): tools, shortcuts, exporting, where files live.
- [Roadmap](docs/roadmap.md) and [architecture decisions](docs/adr/README.md).
- [Map format](TTRPG_FORMAT_SPEC.md) (`.slothmap`).
- [Contributing](CONTRIBUTING.md): branches, commits, local checks (`cargo xtask check`).

## License
Not decided yet; the repository is private until it is.
