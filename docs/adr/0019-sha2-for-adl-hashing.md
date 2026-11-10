# 0019. `sha2` for ADL hashing

- Status: Accepted
- Date: 2026-11-10

## Context
[ADR-0011](0011-architecture-rules-as-adl.md) and [0017](0017-architecture-checks-with-cargo-pup.md) require every rules file to carry the SHA-256 of its ADL file, so the traceability check detects stale rules. Per [0018](0018-dependency-policy.md), a pre-1.0 library needs its own ADR.

## Decision
Use [`sha2`](https://crates.io/crates/sha2) (RustCrypto) in `xtask` only, a dev-tooling crate that's never part of the shipped binary. It's the ecosystem's standard SHA-2 implementation, maintained by the RustCrypto organization and used across the Rust ecosystem (e.g. by cargo itself).

## Consequences
- No hand-written hashing code.
- If the content-addressed asset store ([0009](0009-content-addressed-asset-store.md)) also uses `sha2`, that use is covered by this ADR.
