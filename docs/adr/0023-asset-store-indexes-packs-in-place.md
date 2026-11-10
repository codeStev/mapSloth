# 0023. The asset store indexes packs in place

- Status: Accepted
- Date: 2026-11-10
- Amends: [0009](0009-content-addressed-asset-store.md) (storage of asset files)

## Context
[ADR-0009](0009-content-addressed-asset-store.md) planned to copy every asset into a content-addressed folder (`sha256-<hex>.<ext>`). With a typical library (48 Forgotten Adventures packs, 7.8 GB, 126k object textures) that duplicates gigabytes on disk and makes every import a long copy. Users keep their pack files anyway; Dungeondraft needs them too.

## Decision
- The store **references assets where they are**: inside `.dungeondraft_pack` files (offset + size) or as files in imported folders. Nothing is copied.
- Assets are still **identified by content hash** (SHA-256 of the file bytes, `sha2` per [0019](0019-sha2-for-adl-hashing.md)). Maps reference hashes only ([0008](0008-no-asset-bundling.md)), so every asset is hashed at import, in parallel.
- The SQLite index (`index.sqlite` in the store directory) holds packs, assets (hash, pixel size, format), each asset's locations (pack, path, offset, size), names, categories and tags. One hash can have several locations (duplicates across packs); any of them can serve it.
- Re-importing the same pack id and version is a no-op; a new version replaces that pack's locations (unchanged files keep their hash).
- `mapsloth-adapter-assets` also reads Dungeondraft's JSON metadata (`pack.json`, tag files) with `serde`/`serde_json`, extending the users listed in [0020](0020-file-format-libraries.md).
- If a source file is gone, reading fails with a clear "source missing" error naming the pack. The UI offers re-importing from the new location.

## Consequences
- Imports are fast and need no extra disk space.
- Moving or deleting pack files breaks access until re-import. The hashes, and therefore maps, stay valid.
- A "copy into store" mode (e.g. for portable setups) can be added later without changing the index or the maps.
