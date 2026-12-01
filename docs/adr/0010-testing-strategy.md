# 0010. Testing strategy

- Status: Accepted, amended by [0035](0035-parser-fuzzing-after-v0-1.md) (fuzzing after v0.1)
- Date: 2026-11-09

## Context
The hexagonal architecture ([0002](0002-hexagonal-architecture.md)) makes most logic testable without GPU or UI. Performance is the product's main promise, and the app parses untrusted files.

## Decision
The testing strategy is described in full in [docs/testing-strategy.md](../testing-strategy.md). Key points:
- Architecture tests derived 1:1 from ADL ([0011](0011-architecture-rules-as-adl.md)).
- Pure domain tests plus property tests (proptest).
- Application tests against in-memory fakes of driven ports.
- Shared contract test suites per port, run against every adapter.
- Golden-file snapshot tests for exporters.
- Performance benchmarks against a synthetic mega-pack: **reported** on every PR, **gating** on `develop` and `main` with a regression threshold.
- Parser fuzzing (zip, `.slothmap`, `.slothpack`, PCK) is part of the MVP.
- Screenshot/visual regression tests are deferred until the render spike has picked a backend.
- Synthetic packs only, never purchased ones.

## Consequences
- Fast, deterministic test suites for the core.
- Performance regressions are visible on every PR and block releases.
- Maintaining fakes and contract suites costs effort, but keeps adapters substitutable.
