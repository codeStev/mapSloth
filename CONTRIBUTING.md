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
- Note user-visible changes under *Unreleased* in [CHANGELOG.md](CHANGELOG.md).
- Commit messages follow [Conventional Commits](https://www.conventionalcommits.org/) (`feat:`, `fix:`, `docs:`, `refactor:`, `test:`, `chore:`).

## Releasing
1. Branch `release/X.Y.Z` from `develop`, set `version` in the workspace `Cargo.toml` to `X.Y.Z`, move the *Unreleased* entries of [CHANGELOG.md](CHANGELOG.md) under the version and finish fixes there.
2. Optional: run the **release** workflow by hand on the branch (Actions → release → Run workflow) to get the AppImage, the Windows zip and the APK as artifacts and try them. Locally, `packaging/linux/build-appimage.sh` builds the AppImage into `target/dist`.
3. Merge into `main` (`--no-ff`), tag `vX.Y.Z` and push the tag: the release workflow checks the tag against the version, builds the packages and publishes the GitHub release with `SHA256SUMS` (0.x as pre-releases, ADR-0037). Merge back into `develop`.

### The Android signing key
The APK is signed with a key only the project owner has (ADR-0102). Android updates an installed app only with the same key, so back up the file and its password outside GitHub.

1. Create it once: `keytool -genkeypair -keystore mapsloth-release.jks -storetype PKCS12 -alias mapsloth -keyalg RSA -keysize 4096 -validity 10000`. The alias must be `mapsloth`.
2. Add two repository secrets (Settings › Secrets and variables › Actions): `ANDROID_KEYSTORE_BASE64` (the output of `base64 -w0 mapsloth-release.jks`) and `ANDROID_KEYSTORE_PASSWORD`.

Without them, a tag's release fails; a run by hand builds an unsigned APK, which can't be installed.

Locally: `packaging/android-licenses.sh` (needs cargo-about), then in `android/` `MAPSLOTH_KEYSTORE=<file> MAPSLOTH_KEYSTORE_PASSWORD=… ./gradlew assembleRelease`. The version comes from the workspace `Cargo.toml`.

## Setup
- Stable Rust (see `rust-version` in `Cargo.toml`).
- Architecture lints (ADR-0017): `rustup toolchain install nightly-2026-01-22 --profile minimal --component rust-src,rustc-dev,llvm-tools-preview`, then `cargo +nightly-2026-01-22 install cargo_pup --version 0.1.9 --locked`. The nightly is only used by cargo-pup.
- Dependency policy: `cargo install cargo-deny --locked`.
- `cargo install` puts both tools into `~/.cargo/bin`; that directory must be on your `PATH` (also in non-login shells and IDE terminals), or `cargo xtask check` fails at the pup step with "no such command: `pup`".
- Before pushing: `cargo xtask check` (fmt, clippy, tests, architecture lints and, with the Android SDK in `ANDROID_HOME`, the Android app's `./gradlew check`: detekt, Android Lint, ArchUnit, tests). `cargo xtask check --full` also runs the violating fixture and `cargo deny check`, i.e. everything CI does.
- Android test builds: every CI run on a branch has the debug APK under *Artifacts* (`mapsloth-debug-apk`, 14 days). All debug builds are signed with `android/debug.keystore`, so they install over each other. That key is public: install debug APKs only from this repository's CI or your own build. They are an app of their own, "MapSloth Test" (`app.mapsloth.debug`), beside the released one ([ADR-0114](docs/adr/0114-android-test-builds-are-an-app-of-their-own.md)). The newest five of `develop` and the newest of up to five feature branches ([ADR-0121](docs/adr/0121-test-builds-of-feature-branches.md)) are also on the public pre-release `test-builds`, which the app's *Versions* reads ([ADR-0115](docs/adr/0115-installing-builds-from-within-the-android-app.md)); CI fills it with `packaging/publish-test-build.sh`.

## Architecture
- Read [docs/architecture/overview.md](docs/architecture/overview.md) before changing crate structure.
- Changes to crate boundaries, ports, the file format, notable dependencies or ADL rules need an ADR in `docs/adr/` (see [docs/adr/README.md](docs/adr/README.md)).
- Every ADL file in `docs/architecture/` has exactly one cargo-pup rules file in `xtask/src/rules/` and vice versa ([ADR-0011](docs/adr/0011-architecture-rules-as-adl.md), [ADR-0017](docs/adr/0017-architecture-checks-with-cargo-pup.md)).
- New pre-1.0 dependencies need an ADR ([ADR-0018](docs/adr/0018-dependency-policy.md)); `deny.toml` enforces bans and licenses.

## License and contributions
MapSloth is GPL-3.0-or-later; `sloth-format`, `mapsloth-plugin-api` and the format spec are MIT ([ADR-0057](docs/adr/0057-licensing.md)). Contributions from outside the project need a contributor license agreement (CLA) that also allows the project owner to relicense them (e.g. for a closed build); a sign-off (DCO) is not enough. The CLA isn't set up yet, so pull requests from others can't be merged until it is.

- New dependencies must be permissively licensed: `cargo deny check` (`deny.toml`) and the license notices (`packaging/third-party-licenses.sh`, `about.toml`, needs `cargo install cargo-about --locked --features cli`) both fail otherwise.
- Packages ship `LICENSE`, `LICENSE-MIT` and the generated `THIRD-PARTY-LICENSES.html`.

## Testing
See [docs/testing-strategy.md](docs/testing-strategy.md). Never use purchased asset packs in tests; tests build small synthetic packs and image folders themselves.
