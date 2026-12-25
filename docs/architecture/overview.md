# Architecture Overview

MapSloth follows a hexagonal architecture ([ADR-0002](../adr/0002-hexagonal-architecture.md)). Dependency rule: **adapters → session → application → domain**; the UIs share their behaviour through `mapsloth-session` ([ADR-0098](../adr/0098-a-session-layer-shared-by-the-uis.md)).

```
 driving adapters                         driven adapters
 ┌──────────────────────────┐             ┌──────────────────────────────┐
 │ mapsloth-ui-slint (UI)   │             │ mapsloth-adapter-file        │  scenes, recovery, prefabs, settings
 │ mapsloth-tools (built-in │             │ mapsloth-adapter-assets      │  SQLite index of packs in place, decoding
 │ tools), mapsloth-mcp     │             │ mapsloth-import-dungeondraft │  Importer
 └────────────┬─────────────┘             │ mapsloth-export-foundry,     │  Exporter, VttLink, PrintWriter
              │ intents in, events out    │   -uvtt, -image, -pdf        │
 ┌────────────▼─────────────┐             │ mapsloth-render              │  Viewport (OpenGL)
 │ mapsloth-session: the    │             └──────────────┬───────────────┘
 │ app's behaviour (0098)   │                            │ implements ports
 └────────────┬─────────────┘                            │
 ┌────────────▼──────────────────────────────────────────▼───────────────┐
 │ mapsloth-application: use cases, ports, bake                          │
 │ ┌───────────────────────────────────────────────────────────────────┐ │
 │ │ mapsloth-domain: Scene, Level, Layer, PlacedObject, Wall, Door,   │ │
 │ │ Light, Fill, Path, Fluid, Portal, Note, Command (apply/invert)    │ │
 │ └───────────────────────────────────────────────────────────────────┘ │
 └───────────────────────────────────────────────────────────────────────┘
 mapsloth-session     the app's behaviour shared by the UIs: intents in, events and view state out (ADR-0098); files, unsaved changes, autosave, tool hosting, the selection, editing, the clipboard, the view, the library (search, filters, recent, dragging assets), stamps, levels and layers, map collections, the background jobs (export, print, sending to a VTT, importing packs), the checklist, the command registry, portals, the Wall check, service-plugin hosting and building the map frame; the UI crates depend on it alone (ADL), the parity gate in `cargo xtask check` keeps the UIs using all of it
 mapsloth-plugin-api  published plugin traits (Tool, Service, Exporter, PrintWriter, VttLink, Importer; AssetSource to come)
 mapsloth-app         the desktop's composition root: its directories, the MCP server, the system password store, the GL viewport (ADR-0100)
 mapsloth-android     Android's composition root: a cdylib exposing the session to the Compose UI through UniFFI (ADR-0101), drawing on the GLSurfaceView's GL thread (ADR-0106)
 mapsloth-scenarios   tests only: the scenario runners for the session and the desktop window, with the real tools and adapters (ADR-0108)
 mapsloth-wiring      the wiring both composition roots share: which adapter stands behind which port, from a platform's directories (ADR-0100)
 mapsloth-image-encoding  encodes baked images as PNG, WebP or JPEG; and bytes as base64; shared by the exporters and the MCP server, no adapter itself (ADR-0118)
 sloth-format         shared kernel: .slothmap / .slothpack / .slothcollection DTOs, migrations, zip I/O
 mapsloth-ui-slint    the desktop's window: `ui/main.slint` lays out the parts and connects them; each part is a file with its component and its state in a `global …State`, which the Rust side fills (`ui.global::<LevelState>()`); what several parts share is in `ui/state.slint`
 sloth-ui             the suite's Slint components, design tokens and fonts (ADR-0060); used by mapsloth-ui-slint only
```

## Ports
- **Driving (in):** use-case types in `mapsloth-application`: `Document` (new, open, save, save as, unsaved changes), `SceneEditor` (execute, undo, redo), plus per-feature use cases (walls, doors, lights, fills, paths, fluids, terrain, portals, levels, prefabs, scatter, selection, snapping, autosave, `bake`).
- **Driven (out)**, in `mapsloth-application::ports` unless noted:

| Port | Implemented by |
|---|---|
| `SceneRepository` | `FileSceneRepository` (`mapsloth-adapter-file`) |
| `RecoveryStore` | `FileRecoveryStore` (`mapsloth-adapter-file`, ADR-0029) |
| `CollectionStore` | `FileCollectionStore` (`mapsloth-adapter-file`, ADR-0119) |
| `PrefabStore` | `FilePrefabStore` (`mapsloth-adapter-file`, ADR-0034) |
| `SettingsStore` (`application::settings`) | `FileSettingsStore` (`mapsloth-adapter-file`) |
| `SecretStore` (`application::secrets`) | `SystemSecretStore` (`mapsloth-adapter-file`, ADR-0078); on Android `DeviceSecretStore` (`mapsloth-android`), sealed with a Keystore key (ADR-0111) |
| `AssetLibrary` | `SqliteAssetLibrary` (`mapsloth-adapter-assets`, ADR-0023/0024) |
| `AssetImages` | `AssetImageDecoder` (`mapsloth-adapter-assets`, ADR-0025) |
| `PackBuilder` (`application::pack_builder`) | `FilePackBuilder` (`mapsloth-adapter-assets`, ADR-0131) |
| `MapPackager` (plugin API) | `FoundryMapPackager` (`mapsloth-export-foundry`, ADR-0132) |
| `AssetLookup` | the UI's asset cache; `LibraryLookup` for baking |
| `Viewport` | `GlViewport` (`mapsloth-render`) |
| `IdGenerator` | `RandomIdGenerator` (`mapsloth-wiring`); `SequentialIdGenerator` in tests |
| `Exporter` (plugin API) | `FoundryExporter`, `UvttExporter`, `ImageExporter` (ADR-0027, ADR-0118); run through `ExportJob` (plugin API), which bakes, makes the folder and saves the map's copy, for the session and the MCP server alike |
| `VttLink` (plugin API) | `FoundryVttLink`: sends a map into a running Foundry world through the REST API relay (ADR-0073) |
| `ModRuntime` (plugin API) | `WasmModRuntime` (`mapsloth-mods`, ADR-0134): runs `.slothmod` files, whose parts arrive as `Tool`, `Exporter`, `Importer` and `MapCommand` |
| `PrintWriter` (plugin API) | `PdfPrintWriter` (`mapsloth-export-pdf`, ADR-0091); called through `write_print` |
| `Importer` (plugin API) | `DungeondraftImporter` |
| `Service` (plugin API) | `McpService` (`mapsloth-mcp`, ADR-0038); reaches the map through `Host`; `mapsloth-app --mcp-stdio` bridges stdio clients to it (ADR-0040) |

## Key rules
| Rule | ADR |
|---|---|
| Domain model is separate from file DTOs; mapping lives in `mapsloth-adapter-file`. Unknown fields travel losslessly as `extra` in the DTOs and as `Opaque` in the domain. | [0005](../adr/0005-domain-model-separate-from-file-dtos.md), [0020](../adr/0020-file-format-libraries.md) |
| Every scene mutation is an invertible `Command`. | [0006](../adr/0006-command-based-editing.md) |
| Built-in features are implemented through plugin traits: exporters, importers and all tools (`mapsloth-tools`); the UI only routes input to the active tool and draws its overlay and panel. | [0007](../adr/0007-plugin-traits-from-day-one.md), [0036](../adr/0036-tool-interface.md) |
| Map files reference assets by hash + pack id/version; no bundling. | [0008](../adr/0008-no-asset-bundling.md) |
| The scene is in grid-unit floats; pixels only in `mapsloth-render`, the CPU bake (`application::bake`) and the exporters, the `Viewport` frame, the plugin API's pointer input and pick distances, and asset images. Paper millimetres only in `application::print`, the print writers and the print preview. | [0002](../adr/0002-hexagonal-architecture.md), [0054](../adr/0054-where-pixels-may-appear.md), [0091](../adr/0091-printing-maps-as-a-poster-pdf.md) |
| Rendering sits behind the `Viewport` port: our own instanced OpenGL renderer, drawn as underlay of the Slint UI. | [0014](../adr/0014-own-gpu-renderer-in-native-toolkit.md), [0015](../adr/0015-ui-toolkit.md) |
| Exports are baked on the CPU (`application::bake`) and written by `Exporter` adapters. | [0027](../adr/0027-cpu-baking-and-exporters.md) |

## Performance strategy
([ADR-0009](../adr/0009-content-addressed-asset-store.md), [ADR-0023](../adr/0023-asset-store-indexes-packs-in-place.md))
- Index packs once into SQLite, in place (no copying), with FTS5 full-text search.
- Thumbnail-first, virtualized asset browser; no index queries on the UI thread.
- Decoding on background threads with a shared LRU image cache; GPU texture slots reused least-recently-used, with mipmaps.
- Planned: spatial index for culling and hit-testing, per-layer baked tile cache.
- Budgets: 60 fps pan/zoom at 20k visible sprites; cold start under 2 s with 100k indexed assets (to be measured by the performance benchmark, see the roadmap).

## Architecture rules
`mapsloth-tools` is listed with the adapters in `hexagonal.adl` (it sits outside the application and is wired by the composition root) and with the core in `external-libraries.adl` (it is pure Rust: no toolkit, OpenGL, SQLite or serialization). Both are meant. The composition roots (`mapsloth-app`, `mapsloth-android`), `mapsloth-wiring` and the test-only `mapsloth-scenarios` form `App` there: nothing else may depend on them. Only the UI adapter goes through the session; the other adapters know the application's ports and the plugin API. Only `mapsloth-adapter-file` knows `sloth-format`. The wiring names no root and no UI, and the Android root never names the desktop's root or its Slint UI. That the desktop root doesn't name the Android one isn't a lint (a violating fixture for both directions would be a dependency cycle); `mapsloth-app` is a binary, so nothing can depend on it anyway.

Rules are written in ADL in this directory: [`hexagonal.adl`](hexagonal.adl), [`external-libraries.adl`](external-libraries.adl), [`naming.adl`](naming.adl). Each has exactly one cargo-pup rules file in `xtask/src/rules/` ([ADR-0011](../adr/0011-architecture-rules-as-adl.md), [ADR-0017](../adr/0017-architecture-checks-with-cargo-pup.md)). Run `cargo xtask pup`.

The Android app's Kotlin has rules of its own: [`android.adl`](android.adl) (packages `ui`, `bridge`, `platform`, `app`; only `bridge` holds the live session) and [`android-naming.adl`](android-naming.adl), each with one ArchUnit rules file in `android/app/src/test/kotlin/app/mapsloth/architecture/` and a violating fixture in `android/arch-fixtures` ([ADR-0104](../adr/0104-the-android-ui-follows-the-same-rules.md), [ADR-0110](../adr/0110-the-compose-ui-reads-the-generated-data-types.md)).
