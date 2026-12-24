# MapSloth

A native battlemap editor for tabletop RPGs, built to stay fast with huge asset packs. It opens Dungeondraft packs (indexed in place, no copying) and Dungeondraft maps, draws maps with its own GPU renderer, and exports to Foundry VTT and Universal VTT (`.dd2vtt`).

Status: pre-release (working towards v0.1). Linux, Windows and Android tablets are the target platforms.

## Install
Releases are on the [GitHub releases page](https://github.com/codeStev/mapSloth/releases):
- **Linux:** download `MapSloth-<version>-x86_64.AppImage`, make it executable (`chmod +x`) and run it. Needs OpenGL 3.3 and fontconfig, which desktops have.
- **Android tablets** (Android 11 or newer, arm64): download `MapSloth-<version>-android-arm64.apk` and open it; see the [user guide](docs/user-guide.md#on-android-tablets).
- **Windows:** unzip `MapSloth-<version>-windows-x86_64.zip` and run `MapSloth.exe`.

`SHA256SUMS` lists the files' checksums.

## Run it (from source)
Requirements: stable Rust 1.92 or newer and OpenGL 3.3 (or OpenGL ES 3.0) graphics. On Linux you also need the fontconfig and xkbcommon development packages.

```sh
cargo run --release -p mapsloth-app              # a new map
cargo run --release -p mapsloth-app my.slothmap  # open a map
```

Then import your packs with **Import packs…** (Dungeondraft `.dungeondraft_pack` files) or **Folder…** (a folder of images) in the Assets panel. Packs stay where they are; MapSloth only indexes them.

## Documentation
- [User guide](docs/user-guide.md): tools, shortcuts, exporting, where files live.
- [Changelog](CHANGELOG.md): what each version brings.
- [Roadmap](docs/roadmap.md) and [architecture decisions](docs/adr/README.md).
- [Map format](TTRPG_FORMAT_SPEC.md) (`.slothmap`).
- [Contributing](CONTRIBUTING.md): branches, commits, local checks (`cargo xtask check`).

## License
- The app is licensed under the [GNU General Public License v3.0 or later](LICENSE).
- The map format (`sloth-format`, [TTRPG_FORMAT_SPEC.md](TTRPG_FORMAT_SPEC.md)) and the plugin API (`mapsloth-plugin-api`) are licensed under the [MIT License](LICENSE-MIT), so other tools and mods can use them freely.
- The packages include the licenses of all dependencies (`THIRD-PARTY-LICENSES.html`; in the Android app under **About**).

See [ADR-0057](docs/adr/0057-licensing.md) for the reasoning. Contributions need a contributor license agreement; see [CONTRIBUTING.md](CONTRIBUTING.md).
