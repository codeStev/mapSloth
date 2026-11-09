# 0012. Gitflow branching and release process

- Status: Accepted
- Date: 2026-11-09

## Context
MapSloth will ship versioned releases to end users while development continues. A clear separation between the released state and the next release is needed, including a path for urgent fixes.

## Decision
Gitflow, described in detail in [CONTRIBUTING.md](../../CONTRIBUTING.md):

| Branch | From | Merges into | Purpose |
|---|---|---|---|
| `main` | — | — | Current release. Every commit is a tagged release `vX.Y.Z`. |
| `develop` | `main` | — | Integration branch for the next release. |
| `feature/<topic>` | `develop` | `develop` | New work. |
| `release/<X.Y.Z>` | `develop` | `main` (tag) **and** `develop` | Stabilization: version bump, changelog, bugfixes only. |
| `hotfix/<X.Y.Z>` | `main` | `main` (tag) **and** `develop` | Urgent fixes to the current release. |

- `main` and `develop` are protected: PR and green CI required, no direct pushes.
- Release and hotfix merges use merge commits (`--no-ff`).
- Semantic Versioning; Conventional Commits for changelog generation.
- CI runs the full Linux + Windows matrix on PRs to `develop` and `main`. Tags on `main` trigger the release build (AppImage, MSI).

## Consequences
- `main` always reflects what users have.
- Hotfixes don't pull in unreleased work.
- More branches and merges than trunk-based development.
