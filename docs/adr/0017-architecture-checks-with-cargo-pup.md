# 0017. Architecture checks with cargo-pup, run like Clippy

- Status: Accepted
- Date: 2026-11-10
- Amends: [0011](0011-architecture-rules-as-adl.md) (test library and test layout)

## Context
[ADR-0011](0011-architecture-rules-as-adl.md) requires every architecture rule to be written in ADL and enforced by exactly one executable check, and left the tool open. Options evaluated in Phase 0:

| | Crate/library deps | Module deps | Naming / item rules | Toolchain | Maturity |
|---|---|---|---|---|---|
| Archaven 1.1 | ❌ | ✅ (paths) | ❌ | stable | young, single author |
| [cargo-pup](https://github.com/DataDog/cargo-pup) 0.1.x | ✅ (imports) | ✅ | ✅ structs by trait, visibility, module/function rules | pinned nightly, compiler internals | DataDog org, actively maintained, one main maintainer |
| Own `cargo metadata` + `syn` checker | ✅ | ✅ (syntactic) | ✅ (syntactic) | stable | ours |

## Decision
- Architecture rules are enforced with **cargo-pup**, which runs **like Clippy**: as a lint step (`cargo pup`), locally and in CI, not wrapped in tests.
- This is a **dev-tooling exception** to the dependency policy ([0018](0018-dependency-policy.md)): pup is 0.1.x and needs its pinned nightly (`nightly-2026-01-22` with `rust-src rustc-dev llvm-tools-preview`). The nightly is used **only** for the lint run; pup builds into `.pup/`, and product builds stay on stable.
- Layout (replaces ADR-0011's `tests/architecture/<name>.rs`):
  - `docs/architecture/<name>.adl` ↔ `xtask/src/rules/<name>.rs` (with `-` in the ADL name written as `_`), exactly 1:1.
  - The rules file starts with `// ADL: docs/architecture/<name>.adl sha256=<hex>` and exposes `pub fn rules(r: &mut Rules)`. The `Rules` recorder takes the quoted `ASSERT` line together with each lint, so traceability compares quotes with the ADL in order.
  - **Each `ASSERT` becomes one or more named pup lints** (`<adl>::assert_<n>[::<target>]`, one per `FOREACH` element), registered together with the verbatim `ASSERT` line. (ADR-0011 asked for one test function per `ASSERT`; with pup every check is a full compiler run, so rules are grouped per file instead.)
- `cargo xtask pup` merges all rules into the committed **`pup.ron`** and runs `cargo pup`. Plain `cargo pup` works too.
- `cargo xtask check` is the single local entry point: fmt, clippy, build, tests, pup.
- **Traceability** is a normal stable test in `xtask` (`cargo test`). It checks 1:1 file mapping, current hashes, that the set of quoted `ASSERT` lines equals the ADL's `ASSERT` lines, and that `pup.ron` is up to date.
- **Rules must demonstrably fire:** `xtask/fixtures/violating/` is a minimal workspace with one violation per lint (real crate names, empty stand-ins for `slint`, `glow` etc.). `cargo xtask pup --fixture` generates the same rules at `Warn` severity (an `Error` would stop compiling the crates downstream) and succeeds only if every lint reports there.
- **Known gap and mitigations:** pup's import rules see `use` declarations only. Clippy's `absolute_paths` lint (`clippy.toml`: only `std`/`core`/`alloc` allowed) forces cross-crate paths through `use`. `cargo-deny` `wrappers` additionally enforce the Cargo-level edges for adapters and platform libraries ([0018](0018-dependency-policy.md)).

## Consequences
- Compiler-precise checks, including naming conventions (e.g. implementors of `Command` must be named `*Command`).
- Contributors need the pinned nightly and `cargo install cargo_pup` (documented in CONTRIBUTING.md). CI installs and caches them.
- Pup upgrades may bump the pinned nightly; that's an explicit, reviewed change.
- Fallback if pup stalls or breaks: replace the rules files with an own `cargo metadata` + `syn` checker. The ADL files stay unchanged.
