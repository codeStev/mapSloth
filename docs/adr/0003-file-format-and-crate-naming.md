# 0003. File format and crate naming

- Status: Accepted
- Date: 2026-11-09

## Context
[`TTRPG_FORMAT_SPEC.md`](../../TTRPG_FORMAT_SPEC.md) uses the working titles `.mapx` (map) and `.mapack` (asset pack). The application is called MapSloth and the names should fit it. File extensions and namespaces are hard to change after the first release.

## Decision
- Map file: **`.slothmap`** (replaces `.mapx`).
- Asset pack: **`.slothpack`** (replaces `.mapack`).
- MapSloth's own `extensions` namespace: **`app.mapsloth`**.
- Suite-shared crates use the prefix **`sloth-`** (e.g. `sloth-format`); MapSloth-specific crates use **`mapsloth-`**.
- The semantics of `TTRPG_FORMAT_SPEC.md` stay valid; wherever it says `.mapx`/`.mapack`, read `.slothmap`/`.slothpack`.

## Consequences
- Consistent branding across files, crates and namespaces.
- Open point: if the TTRPG suite later gets its own brand, the shared format and `sloth-*` crates may need renaming. This must be decided before the first public release, because renaming afterwards is a schema break.
