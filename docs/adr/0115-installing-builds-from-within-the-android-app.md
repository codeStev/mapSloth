# 0115. Installing builds from within the Android app

- Status: Proposed
- Date: 2026-12-24
- Refines: [0102](0102-android-build-and-release.md) (where builds are published), [0114](0114-android-test-builds-are-an-app-of-their-own.md)

## Context
MapSloth isn't on Play, so no store updates it. Releases have to be found and downloaded by hand, and CI's test builds only by someone signed in to GitHub, as a zip to unpack. The roadmap asks for a list of builds in the app, to pick one from and install it.

## Considered Options
Where test builds come from:
1. **A public pre-release that CI fills:** anyone can read it, as release files are.
2. CI artifacts through GitHub's API: they need an account's token in the app.
3. A download server of our own: something to run and to trust.

Who downloads:
1. **Kotlin in `platform`,** with Android's HTTP client and JSON reader: Android only, no new library.
2. The Rust core with `ureq`: the desktop has no use for it, and only the Foundry adapter talks HTTP ([0073](0073-direct-foundry-export.md)).

## Decision
Option 1 in both.
- **Test builds:** once all checks of a push to `develop` are green, CI adds its debug APK to the pre-release `test-builds` and keeps the newest five (`packaging/publish-test-build.sh`). Feature branches aren't published for now.
- **The list:** *Versions* on the start screen reads the repository's releases from GitHub's public API, without an account, only when it is opened. It shows files named like MapSloth's APKs, from this repository's downloads, for which GitHub states a SHA-256.
- **Which build is installed:** CI puts the commit into a test build's version name (`0.2.0-test+abc1234`).
- **Refusals said beforehand:** Android refuses an older version code, or another signing key (test builds from before 0114). The list says so and what to uninstall.
- **Installing:** the download is checked against the SHA-256 and handed to Android's own installer, which asks the user. The app may request this (`REQUEST_INSTALL_PACKAGES`); nothing is installed silently and nothing is looked up in the background.
- **Structure:** the port `BuildSource` in `bridge`, `GitHubBuildSource` in `platform`. The session isn't involved, so there is nothing to declare in `ui-parity.toml`.

## Consequences
- `develop` can be tried on a tablet minutes after a merge.
- The hash protects against damaged downloads, not against someone who can change the releases. For updates Android's signature check does, but the test builds' key is public ([CONTRIBUTING.md](../../CONTRIBUTING.md)).
- GitHub allows 60 requests an hour without an account from one address; the list says when it was refused.
- The releases page shows one more entry, marked as a pre-release.
- A CI job gets write access to the repository's contents, only on `develop`.
