# 0053. serde in adapters for their own formats

- Status: Proposed (written during a code review; please review)
- Date: 2026-11-13
- Amends: [0020](0020-file-format-libraries.md) (where `serde`/`serde_json` may be used)

## Context
[0020](0020-file-format-libraries.md) allows `serde` and `serde_json` only in `sloth-format` and `mapsloth-adapter-file`, so that the file format stays in one place and the core stays free of serialization. [0038](0038-mcp-server-plugin.md) added `mapsloth-mcp` as an exception. In the meantime more adapters read or write formats of their own with the same two libraries, without a decision on record:

- `mapsloth-adapter-assets`: Dungeondraft pack metadata (`pack.json`, tag files),
- `mapsloth-export-foundry`, `mapsloth-export-uvtt`: the exported JSON,
- `mapsloth-import-dungeondraft`: `.dungeondraft_map` (JSON),
- `mapsloth-adapter-file`: the settings file and recovery metadata, besides the map format.

The architecture rule that is actually checked (`external-libraries.adl`) already says something else than 0020's text: the core (`mapsloth-domain`, `mapsloth-application`, `mapsloth-plugin-api`, `mapsloth-tools`) has no dependency on `serde`, `serde_json` or `zip`; adapters are free.

## Decision
- **Adapters may use `serde` and `serde_json` for the external formats they own** (exports, imports, pack metadata, settings, protocol messages). Both are stable 1.x libraries with broad use ([0018](0018-dependency-policy.md)); no further ADR per adapter.
- **The core never does**: no serialization library in `mapsloth-domain`, `mapsloth-application`, `mapsloth-plugin-api`, `mapsloth-tools`. Enforced by `external-libraries.adl`.
- **The map and pack format stays in `sloth-format`**: its DTOs are defined only there and mapped to the domain only in `mapsloth-adapter-file` ([0005](0005-domain-model-separate-from-file-dtos.md)). Enforced by `hexagonal.adl` and `deny.toml` (`sloth-format` is a dependency of `mapsloth-adapter-file` only).
- `zip` stays with the map format (`sloth-format`, `mapsloth-adapter-file`).

## Consequences
- The written rule matches the code and the lints; nothing changes in the code.
- An adapter can still leak its format's types into its public API; reviews keep DTOs private to the adapter (as they are today).
- If accepted, 0020's status line gets "amended by 0053".
