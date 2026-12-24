# 0121. Test builds of feature branches

- Status: Proposed
- Date: 2026-12-24
- Refines: [0115](0115-installing-builds-from-within-the-android-app.md) (it published `develop` only)

## Context
A feature can be tried on a tablet only once it is merged into `develop`. Trying it before would find problems while the branch is still open.

## Considered Options
1. **The same pre-release,** with the branch in the file name.
2. A pre-release per branch: a tag and an entry on the releases page for each.
3. On request only (a label or a manual run): one more step for whoever wants to try something.

## Decision
Option 1.
- CI publishes the debug APK of every push to `feature/*`, once all checks are green, as `MapSloth-Test-<version>-<branch>-<commit>-android-arm64.apk`. *Versions* shows the branch.
- Kept are `develop`'s newest five and the newest build of each of the five feature branches built last. Builds of deleted branches go with the next publishing, which a merge into `develop` is.
- Every branch has its own concurrency group in CI, so branches don't cancel each other's publishing.

## Consequences
- Installed apps from before this decision don't know the longer names and don't list them.
- A test build of a branch is less finished than one of `develop`, and it writes to the same maps folder ([0114](0114-android-test-builds-are-an-app-of-their-own.md)).
- The publishing job, with write access to the repository's contents, runs on feature branches too: on pushes to this repository, never for pull requests from forks.
