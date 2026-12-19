# 0097. Android tablets with a native Compose UI

- Status: Accepted (by the project owner on 2026-12-19)
- Date: 2026-12-19
- Extends: [0013](0013-mvp-scope-and-platforms.md) (platforms)
- Supersedes: [0059](0059-workbench-desktop-layout.md)'s line "tablets get a UI of their own later, on the same tools and panels … designed after the Android spike" in how it is built (no longer on Slint)

## Context
The project owner wants MapSloth on an Android tablet, to draw maps with a pen. The Android spike ([research](../research/android-spike.md), branch `feature/android-spike`) ran the whole desktop app on Slint's Android backend on a Galaxy Tab S6 Lite. What it showed:
- **Unchanged and fast:** the Rust core, the asset index in place, the file format and our GL renderer (60 fps on a 629-object map).
- **Gaps in Slint's Android backend:**
  - scroll events hit a `todo!()` and crash the app;
  - pen pressure and tool type are not passed on;
  - the back button closes the activity.

The owner doesn't want to depend on Slint releasing fixes for its Android backend, or keep a fork. And the app should feel natural to Android users.

## Considered Options
1. **Slint's Android backend:** the spike's way. One UI, but it depends on Slint's Android fixes and doesn't feel like an Android app.
2. **Slint on our own Android platform layer** (`slint::platform::Platform`, public `FemtoVGRenderer`). We'd own input, but also text input, insets and lifecycle, and it still looks like the desktop workbench.
3. **A native Android UI (Kotlin, Jetpack Compose, Material 3) over the shared Rust core.**

## Decision
Option 3.
- **Platforms:** Linux, Windows and **Android tablets** (landscape, 10" and up, pen and touch first). Android phones aren't a target.
- **Desktop UI:** stays Slint ([0015](0015-ui-toolkit.md), [0059](0059-workbench-desktop-layout.md)).
- **Android UI:** Jetpack Compose with Material 3, as a second driving adapter. Both UIs use the same session layer ([0098](0098-a-session-layer-shared-by-the-uis.md)), and their behaviour is kept the same by architecture tests ([0099](0099-ui-parity-through-the-session-contract.md)).
- **The map:** drawn by `mapsloth-render`'s `GlViewport` into a GLES 3 `SurfaceView`.
- **Files:** maps and packs live in the shared folder `Documents/MapSloth`, read with *All files access* (`MANAGE_EXTERNAL_STORAGE`). Packs stay indexed in place ([0023](0023-asset-store-indexes-packs-in-place.md)). This rules out Google Play, which is accepted: the app is sideloaded.
- **Delivery:** a signed APK on GitHub releases ([0102](0102-android-build-and-release.md)).
- **Feel:** whatever Android provides natively is used:
  - system back;
  - the share sheet for exports;
  - `PrintManager` for the poster PDF;
  - insets, keyboard and accessibility;
  - the stylus API (pressure, tilt, hover, tool type for palm rejection);
  - pinch and pan gestures.

  The screens are designed on the design canvas before they are built.

## Consequences
- Two UI codebases (Slint, Compose). Every feature is built in both, in the same PR ([0099](0099-ui-parity-through-the-session-contract.md)).
- The app logic now inside `mapsloth-ui-slint` moves into `mapsloth-session` first ([0098](0098-a-session-layer-shared-by-the-uis.md)). The desktop UI shrinks to a view of it.
- Kotlin, Gradle and the Android SDK/NDK join the toolchain ([0102](0102-android-build-and-release.md)).
- **Not on Android at first:**
  - MCP, since a tablet isn't where an assistant runs;
  - *Show in folder*, replaced by sharing;
  - door-sound preview, until checked on Android.

  These are declared differences in `ui-parity.toml`.
- No Slint Android backend, so its gaps don't matter. The spike's code stays on its branch ([0016](0016-spikes-stay-on-feature-branches.md)).
