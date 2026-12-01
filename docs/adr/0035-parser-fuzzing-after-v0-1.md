# 0035. Parser fuzzing after v0.1

- Status: Accepted (decided by the project owner on 2026-11-11)
- Date: 2026-11-11
- Amends: [0010](0010-testing-strategy.md)

## Context
[0010](0010-testing-strategy.md) made parser fuzzing (zip, `.slothmap`, `.slothpack`, PCK) part of the MVP. v0.1 is now an internal release, not a public one: the files it opens come from the project owner, not from strangers. Fuzzing still matters before files from others are opened.

## Decision
- Parser fuzzing moves from the MVP to after v0.1, before the first public release.
- Scope stays as in 0010, extended by the `.dungeondraft_map` importer: cargo-fuzz targets for zip, `.slothmap`, `.slothpack`, Dungeondraft PCK and `.dungeondraft_map`; findings become regression tests.

## Consequences
- v0.1 ships without fuzzing; a damaged or crafted file may crash it.
- The first public release needs the fuzz targets (roadmap: "First public release").
