# Architecture Overview

MapSloth follows a hexagonal architecture ([ADR-0002](../adr/0002-hexagonal-architecture.md)). Dependency rule: **adapters → application → domain**.

```
            driving adapters                        driven adapters
   ┌──────────────────────────┐            ┌──────────────────────────────┐
   │ mapsloth-ui-slint (UI)   │            │ mapsloth-adapter-file        │ SceneRepository → sloth-format
   │ plugin tools (Tool)      │            │ mapsloth-adapter-assets      │ AssetCatalog, SQLite + CAS, importers
   │ future: CLI / WASM host  │            │ mapsloth-export-foundry/uvtt │ Exporter
   └────────────┬─────────────┘            │ mapsloth-render              │ Viewport / draw-list backend
                │ driving ports (in)       └───────────────▲──────────────┘
        ┌───────▼────────────────────────────────────────────┴─────┐
        │ mapsloth-application: use cases, command bus, ports       │
        │ ┌────────────────────────────────────────────────────┐    │
        │ │ mapsloth-domain: Scene, Layer, Wall, Door, Light,  │    │
        │ │ Command (apply/invert), geometry, spatial index    │    │
        │ └────────────────────────────────────────────────────┘    │
        └───────────────────────────────────────────────────────────┘
   mapsloth-plugin-api  published subset of ports (Tool, Exporter, Importer, AssetSource)
   mapsloth-app         composition root, the only crate that sees everything
   sloth-format         shared kernel: .slothmap / .slothpack DTOs, migrations, zip I/O
```

## Ports
- **Driving (in):** `EditScene` (execute / undo / redo), `OpenMap`, `SaveMap`, `ExportMap`, `ImportPack`, `QueryAssets`.
- **Driven (out):** `SceneRepository`, `AssetCatalog`, `AssetBlobStore`, `Exporter`, `Importer`, `Viewport`, `Clock`, `IdGenerator`.

## Key rules
| Rule | ADR |
|---|---|
| Domain model is separate from file DTOs; mapping lives in `mapsloth-adapter-file`. Unknown fields/extensions travel as opaque `Extensions`. | [0005](../adr/0005-domain-model-separate-from-file-dtos.md) |
| Every scene mutation is an invertible `Command`. | [0006](../adr/0006-command-based-editing.md) |
| Built-in features are implemented through plugin traits. | [0007](../adr/0007-plugin-traits-from-day-one.md) |
| Map files reference assets by hash + pack id/version; no bundling. | [0008](../adr/0008-no-asset-bundling.md) |
| Grid-unit floats everywhere; pixels only in `mapsloth-render` and exporters. | [0002](../adr/0002-hexagonal-architecture.md) |
| Rendering sits behind the `Viewport` port: our own instanced OpenGL renderer, drawn as underlay of the Slint UI. | [0014](../adr/0014-own-gpu-renderer-in-native-toolkit.md), [0015](../adr/0015-ui-toolkit.md) |

## Performance strategy
([ADR-0009](../adr/0009-content-addressed-asset-store.md))
- Index packs once into SQLite; content-addressed, deduplicated files.
- Thumbnail-first, virtualized asset browser.
- On-demand texture decode on background threads, LRU atlas, mip/LOD by zoom.
- Spatial index for culling and hit-testing.
- Per-layer baked tile cache, invalidated per command.
- Budgets: 60 fps pan/zoom at 20k visible sprites; cold start under 2 s with 100k indexed assets.

## Architecture rules
Rules are written in ADL in this directory: [`hexagonal.adl`](hexagonal.adl), [`external-libraries.adl`](external-libraries.adl), [`naming.adl`](naming.adl). Each has exactly one cargo-pup rules file in `xtask/src/rules/` ([ADR-0011](../adr/0011-architecture-rules-as-adl.md), [ADR-0017](../adr/0017-architecture-checks-with-cargo-pup.md)). Run `cargo xtask pup`.
