# 0114. Android test builds are an app of their own

- Status: Proposed
- Date: 2026-12-24
- Refines: [0102](0102-android-build-and-release.md) (the app id)

## Context
Debug builds from CI and releases had the same app id, `app.mapsloth`, but different signing keys. Android refuses to install one over the other, so changing between them means uninstalling, which deletes the settings, stamps, autosave copies, the asset library's index and the VTT connections with their keys.

## Considered Options
1. **A second app id for debug builds:** both are installed side by side.
2. One app id and one key: test builds from any branch, signed with the public debug key, could then replace a release. The release key can't be used either: every branch build would need it.
3. Leave it: uninstall when changing.

For the maps folder: **shared**, or one per app. With one per app, maps and packs (often many gigabytes) would have to be copied.

## Decision
Option 1, with a shared folder.
- Debug builds have the app id `app.mapsloth.debug`, the name "MapSloth Test", an icon with a red background and the version suffix `-test`. Releases keep `app.mapsloth`.
- Everything private to the app (settings, stamps, autosave copies, library index, connections) is separate.
- `Documents/MapSloth` is shared: both apps see the same maps, packs, themes and exports.

## Consequences
- A test build can't harm the released app's private data, and a problem can be compared in both.
- A faulty test build can still damage a map saved with it, and with a map open in both apps the last one to save wins.
- File access, the imported packs and the VTT connections are set up once more in the test app.
- Debug builds from before this decision stay installed as "MapSloth" and have to be uninstalled before the first release is installed.
