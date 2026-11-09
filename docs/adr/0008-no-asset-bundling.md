# 0008. No asset bundling in map files

- Status: Accepted
- Date: 2026-11-09

## Context
[`TTRPG_FORMAT_SPEC.md`](../../TTRPG_FORMAT_SPEC.md) defines a "project mode" (assets referenced by hash and pack) and a "portable mode" (assets embedded in the map, if the license allows). Other suite tools don't need MapSloth's assets. Embedding raises license questions and inflates files.

## Decision
- Map files (`.slothmap`) **never bundle assets**. They reference assets only by content hash plus source pack id and version (project mode). Portable/embedded mode is out of scope.
- The asset store is a **private MapSloth adapter**; other suite tools do not read or write it.
- Opening a map with missing packs or assets must degrade gracefully: placeholder sprites plus a "missing assets" report listing pack id and version.
- VTT exports still bake rasters from the rendered map. That path checks the pack license flag `license.allows.vttExportBaked`.

## Consequences
- Small map files, no redistribution of licensed assets inside maps.
- Sharing a map requires the recipient to own the same packs.
- Missing-asset handling is an MVP requirement, not an afterthought.
