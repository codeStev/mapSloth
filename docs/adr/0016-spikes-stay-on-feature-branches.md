# 0016. Spikes and prototypes stay on feature branches

- Status: Accepted
- Date: 2026-11-10
- Extends: [0012](0012-gitflow-branching.md)

## Context
Phase 0 produced throwaway code: render benchmarks for six frameworks and two UI prototypes. Spikes exist to answer a question and then be thrown away. If they land on `develop`, they become part of the codebase: they get maintained, break CI, and pull in dependencies that fail the project's maturity bar (e.g. egui, iced, Tauri).

## Decision
- Spikes and prototypes live in `spikes/` on their own `feature/*` branch, and **never** merge into `develop` or `main`.
- The branch stays on the remote as the permanent record. Spike CI workflows trigger only on `feature/**` branches.
- Decisions and docs derived from a spike (ADRs, CLAUDE.md, roadmap) go to `develop` through a separate feature branch created from `develop`. They link to the spike branch on GitHub instead of to local paths.
- Production code that reuses spike ideas is rewritten in the product crates, never copied wholesale.

## Consequences
- `develop` contains only product code and docs.
- Spike results stay reproducible from their branches.
- ADR links to spike results point to GitHub branch URLs.
