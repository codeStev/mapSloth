# 0009. Content-addressed asset store with SQLite index

- Status: Accepted, amended by [0023](0023-asset-store-indexes-packs-in-place.md) (assets are indexed in place, not copied)
- Date: 2026-11-09

## Context
Asset packs can hold tens of thousands of images; an editor that loads them eagerly becomes slow. MapSloth's performance thesis: this is an asset-store and rendering problem, not a UI problem.

## Decision
- Assets are stored once, named by content hash (`sha256-<hex>.<ext>`), deduplicated across packs.
- An SQLite index holds asset entries, tags, categories, source pack id/version and license.
- Packs are indexed once on import. Re-importing a pack adds only new hashes.
- Import sources: `.slothpack`, `.dungeondraft_pack` (Godot PCK), plain image folders.
- Thumbnails first; full textures are decoded on demand on background threads into an LRU texture cache with LOD by zoom.
- Only MapSloth writes to the store ([0008](0008-no-asset-bundling.md)).
- Imported assets are never re-exported as a pack unless the license allows it.

## Consequences
- Startup and browsing cost scale with what is visible, not with pack size.
- Requires an import step and a background job system.
- Tests use synthetic packs only, never purchased ones.
