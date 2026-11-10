# Contributing to MapSloth

## Branching: Gitflow
Decided in [ADR-0012](docs/adr/0012-gitflow-branching.md).

| Branch | Created from | Merges into | Purpose |
|---|---|---|---|
| `main` | — | — | Current release. Every commit is a tagged release `vX.Y.Z`. |
| `develop` | `main` | — | Integration branch for the next release. |
| `feature/<topic>` | `develop` | `develop` | New features and non-urgent fixes. |
| `release/<X.Y.Z>` | `develop` | `main` (tagged) and `develop` | Stabilization: version bump, changelog, bugfixes only. |
| `hotfix/<X.Y.Z>` | `main` | `main` (tagged) and `develop` | Urgent fixes to the current release. |

Rules:
- No direct pushes to `main` or `develop`. Every change goes through a PR with green CI.
- Release and hotfix branches are merged with `--no-ff`; the merge into `main` gets the tag `vX.Y.Z`.
- Versions follow [Semantic Versioning](https://semver.org/).
- Spikes and prototypes (`spikes/`) live only on their `feature/*` branch and are never merged into `develop` or `main` ([ADR-0016](docs/adr/0016-spikes-stay-on-feature-branches.md)). Put resulting decisions and docs on a separate branch from `develop`.
- Commit messages follow [Conventional Commits](https://www.conventionalcommits.org/) (`feat:`, `fix:`, `docs:`, `refactor:`, `test:`, `chore:`).

## Setup
- Stable Rust (see `rust-version` in `Cargo.toml`).
- Architecture lints (ADR-0017): `rustup toolchain install nightly-2026-01-22 --profile minimal --component rust-src,rustc-dev,llvm-tools-preview`, then `cargo +nightly-2026-01-22 install cargo_pup --version 0.1.9 --locked`. The nightly is only used by cargo-pup.
- Dependency policy: `cargo install cargo-deny --locked`.
- Before pushing: `cargo xtask check`.

## Architecture
- Read [docs/architecture/overview.md](docs/architecture/overview.md) before changing crate structure.
- Changes to crate boundaries, ports, the file format, notable dependencies or ADL rules need an ADR in `docs/adr/` (see [docs/adr/README.md](docs/adr/README.md)).
- Every ADL file in `docs/architecture/` has exactly one cargo-pup rules file in `xtask/src/rules/` and vice versa ([ADR-0011](docs/adr/0011-architecture-rules-as-adl.md), [ADR-0017](docs/adr/0017-architecture-checks-with-cargo-pup.md)).
- New pre-1.0 dependencies need an ADR ([ADR-0018](docs/adr/0018-dependency-policy.md)); `deny.toml` enforces bans and licenses.

## Testing
See [docs/testing-strategy.md](docs/testing-strategy.md). Never use purchased asset packs in tests; use the synthetic pack generator.
