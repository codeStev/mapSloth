# 0011. Architecture rules as ADL with 1:1 architecture tests

- Status: Accepted, amended by [0017](0017-architecture-checks-with-cargo-pup.md) (tool and test layout)
- Date: 2026-11-09

## Context
Architecture rules (e.g. the hexagonal dependency rule) erode unless they are tested. [ADL (Architecture Definition Language)](https://www.developertoarchitect.com/downloads/adl-ref.pdf) describes such rules as readable pseudo-code:

- Meta data: `TYPE`, `REQUIRES`, `DESCRIPTION`, `PROMPT`
- Artifacts: `DEFINE SYSTEM | DOMAIN | SUBDOMAIN | COMPONENT | LIBRARY | SERVICE | CONST <logical_name> AS <physical_name>`
- Actions: `ASSERT(<condition>)`, `FOREACH $X IN <list> DO <actions> END`
- Keywords: `CLASSES`, `DOMAINS`, `SUBDOMAINS`, `COMPONENTS`, `SERVICES`, `CONTAINED WITHIN`, `CONTAINS`, `DEPENDS ON` / `NO DEPENDENCY on`

ADL is not executable. Rust has ArchUnit-style crates (e.g. [Archaven](https://docs.rs/crate/archaven/1.1.0), `arch_test_core`).

## Decision
1. Architecture rules live in `docs/architecture/<name>.adl`. Each file's `DESCRIPTION` references the ADR it enforces.
2. **Every ADL file has exactly one architecture test, and every architecture test has exactly one ADL file**: `docs/architecture/<name>.adl` ↔ `tests/architecture/<name>.rs`.
3. Tests are written **strictly from the ADL**: each `ASSERT` (including those inside `FOREACH`) becomes one named test function with the ADL line quoted in its doc comment. Nothing is tested that the ADL doesn't state; nothing in the ADL goes untested.
4. Each test file's header contains the SHA-256 of its ADL file. A traceability meta-test (`tests/architecture/traceability.rs`) fails if an ADL has no test, a test has no ADL, a hash is stale, or the number of `ASSERT`s differs from the number of test functions. The meta-test itself is exempt from the 1:1 rule.
5. Changing an ADL file requires updating its test and adding or referencing an ADR in the same PR.
6. Crate-level rules (Cargo dependency graph, banned dependencies) are also written in ADL and tested via `cargo metadata` / `cargo-deny`, following the same 1:1 rule.
7. The test library (Archaven vs. `arch_test_core` vs. a small `syn`-based checker) is evaluated in Phase 0 and recorded in a follow-up ADR.

Example (`docs/architecture/hexagonal.adl`, to be created together with its test in Phase 0):
```
TYPE Structural
DESCRIPTION Hexagonal dependency rule for MapSloth (ADR-0002)
REQUIRES Archaven crate
PROMPT Based on this pseudo-code, write an Archaven test in Rust
DEFINE SYSTEM MapSloth AS mapsloth
DEFINE DOMAIN Domain AS mapsloth_domain
DEFINE DOMAIN Application AS mapsloth_application
DEFINE DOMAIN PluginApi AS mapsloth_plugin_api
DEFINE DOMAIN Adapters AS mapsloth_adapter, mapsloth_export, mapsloth_render, mapsloth_ui
DEFINE LIBRARY Gpui AS gpui
DEFINE LIBRARY Rusqlite AS rusqlite
DEFINE LIBRARY SlothFormat AS sloth_format
ASSERT(Domain has NO DEPENDENCY on {Application, Adapters, Gpui, Rusqlite, SlothFormat})
ASSERT(Application has NO DEPENDENCY on {Adapters, Gpui, Rusqlite, SlothFormat})
ASSERT(PluginApi has NO DEPENDENCY on {Adapters, Gpui})
FOREACH $X IN Adapters DO
   ASSERT($X has NO DEPENDENCY on other Adapters)
END
```
Listing several physical names in one `DEFINE` is a small extension of the ADL reference and is allowed in this project.

## Consequences
- Architecture rules are readable by non-Rust developers and enforced in CI.
- Full traceability: rule ↔ test ↔ ADR.
- No ADL file may be committed without its test, so ADL files are created together with the workspace skeleton in Phase 0.
