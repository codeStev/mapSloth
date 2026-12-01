# 0020. Libraries for the map file format

- Status: Accepted, amended by [0038](0038-mcp-server-plugin.md) (serde in the MCP plugin), [0053](0053-serde-in-adapters-for-their-own-formats.md) (serde in adapters for their own formats)
- Date: 2026-11-10

## Context
`.slothmap` files are zip containers with a JSON manifest (`map.json`) and UUID ids ([`TTRPG_FORMAT_SPEC.md`](../../TTRPG_FORMAT_SPEC.md), [0003](0003-file-format-and-crate-naming.md)). Readers must preserve unknown fields and extensions losslessly. The libraries chosen here define how every map is stored, so they're architecturally relevant ([0018](0018-dependency-policy.md)).

## Decision
| Library | Use | Why |
|---|---|---|
| [`serde`](https://serde.rs) 1.x | DTO (de)serialization in `sloth-format` | The Rust standard for serialization. |
| [`serde_json`](https://crates.io/crates/serde_json) 1.x (`preserve_order`) | `map.json` | Standard JSON implementation; `preserve_order` keeps unknown keys in their original order on save. |
| [`zip`](https://crates.io/crates/zip) 9.x (deflate only) | `.slothmap` container | The maintained zip implementation of the ecosystem. Only the deflate codec is enabled to keep dependencies small. |
| [`uuid`](https://crates.io/crates/uuid) 1.x | UUID text ↔ domain ids in `mapsloth-adapter-file` | Standard UUID implementation. |

Rules:
- Only `sloth-format` and `mapsloth-adapter-file` use these libraries. Domain, application and plugin API stay free of them (`external-libraries.adl`).
- Every DTO keeps unknown fields via `#[serde(flatten)]`. What the domain doesn't model travels through it as an opaque value (`mapsloth_domain::opaque::Opaque`, [0005](0005-domain-model-separate-from-file-dtos.md)).
- Readers accept any `1.x.y` schema version (forward-compatible thanks to lossless unknown fields) and reject other major versions. Migrations run step by step from the stored version.
- Saves are atomic: write to a temporary file next to the target, then rename.

## Consequences
- Maps written by newer 1.x versions of MapSloth or other suite tools open without data loss.
- Values the domain normalizes (e.g. `5` vs. `5.0`, omitted defaults written explicitly, UUID case) may change textually but not semantically.
