# 0013. MVP scope and target platforms

- Status: Accepted
- Date: 2026-11-09

## Context
The MVP must prove the core promise (fast with huge asset packs) and be useful for real sessions, without waiting for every feature of the format spec.

## Considered Options
1. Performance + authoring only, no export.
2. Performance + core authoring + Foundry export.
3. Full spec coverage (fluids, portals, states, notes, all exporters).

## Decision
Option 2, plus Universal VTT export (cheap, validates the semantic model). Platforms: **Linux and Windows**; macOS later. The project is **open source**.

Scope details and the roadmap are in [docs/roadmap.md](../roadmap.md).

## Consequences
- First release is reachable in roughly four phases.
- Roll20, fluids, portals, scene states, hex grids, Dungeondraft map import, WASM mods and macOS come after v0.1.
