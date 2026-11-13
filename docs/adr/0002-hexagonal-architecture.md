# 0002. Hexagonal architecture (ports & adapters)

- Status: Accepted, amended by [0054](0054-where-pixels-may-appear.md) (where pixels may appear)
- Date: 2026-11-09

## Context
Goals are portability, maintainability and extensibility. The UI framework (GPUI) is pre-1.0, the render path is not settled ([0004](0004-gpui-and-render-spike.md)), export targets will grow, and third-party mods must plug in ([0007](0007-plugin-traits-from-day-one.md)). Core logic must not depend on any of these volatile parts.

## Considered Options
1. Classic layered architecture (UI → service → persistence).
2. Hexagonal architecture (ports & adapters) with Cargo crates as boundaries.
3. ECS-style architecture (e.g. Bevy ECS) with systems as features.

## Decision
Option 2. Dependency rule: **adapters → application → domain**, never the reverse.

| Crate | Ring | Responsibility |
|---|---|---|
| `mapsloth-domain` | Domain | Scene model (Scene, Layer, Object, Wall, Door, Light, Note), `Command` (apply/invert), geometry, spatial index. Depends only on `std` and small pure libs. |
| `mapsloth-application` | Application | Use cases, command bus, driving (in) and driven (out) port traits. |
| `mapsloth-plugin-api` | Application | Published subset of ports for plugins: `Tool`, `Exporter`, `Importer`, `AssetSource` (later `LayerKind`). |
| `mapsloth-adapter-file` | Adapter (driven) | `SceneRepository` implementation, maps domain ↔ `sloth-format` DTOs. |
| `mapsloth-adapter-assets` | Adapter (driven) | `AssetCatalog` / `AssetBlobStore`, pack importers. |
| `mapsloth-export-foundry`, `mapsloth-export-uvtt` | Adapter (driven) | `Exporter` implementations. |
| `mapsloth-render` | Adapter (driven) | `Viewport` backend: scene → draw list, culling, LOD, texture cache. |
| `mapsloth-ui-gpui` | Adapter (driving) | GPUI shell, panels, tools UI. |
| `mapsloth-app` | Composition root | Binary; wires adapters to ports. Only crate that sees everything. |
| `sloth-format` | Shared kernel | `.slothmap` / `.slothpack` DTOs, schema migrations, lossless extensions, zip I/O. Suite-shared, no editor deps. |

Ports:
- Driving (in): `EditScene`, `OpenMap`, `SaveMap`, `ExportMap`, `ImportPack`, `QueryAssets`.
- Driven (out): `SceneRepository`, `AssetCatalog`, `AssetBlobStore`, `Exporter`, `Importer`, `Viewport`, `Clock`, `IdGenerator`.

Coordinates are grid-unit floats everywhere; pixels exist only in `mapsloth-render` and exporters.

## Consequences
- Domain and application are testable headless, without GPU, file system or GPUI.
- Swapping GPUI, the render backend or adding exporters touches only adapters.
- Cargo enforces crate-level rules; module-level rules are enforced by architecture tests ([0011](0011-architecture-rules-as-adl.md)).
- More crates and explicit mapping code than a layered monolith.
