# Android tablet spike: findings (2026-12-19)

The roadmap's Android / tablet spike. Its code lives only on the spike branch [`feature/android-spike`](https://github.com/codeStev/mapSloth/tree/feature/android-spike/spikes/android) and never merges ([ADR-0016](../adr/0016-spikes-stay-on-feature-branches.md)).

**Question:** can MapSloth run on an Android tablet for drawing with a pen, on Slint's Android backend?

**Short answer:** yes, and better than expected. The whole desktop app runs unchanged:
- with our own OpenGL map renderer;
- at 60 fps;
- with packs indexed in place.

The blockers are in Slint's young Android backend and in Android's lifecycle, not in MapSloth's core:
- a crash on mouse-wheel events;
- the back button closing the app;
- no pen pressure;
- drawing under the system bars.

## Device
- **Tablet:** Samsung Galaxy Tab S6 Lite, model SM-P620.
- **Chip:** Exynos 1280 with a Mali-G68 GPU (OpenGL ES 3.2).
- **Memory:** 3.8 GB.
- **Screen:** 2000×1200 at density 240, so Slint's scale factor is 1.5.
- **System:** Android 17 (SDK 37).
- **Connection:** adb over Wi-Fi.

## How it was built
- **Crate:** `spikes/android`, its own Cargo workspace, a `cdylib` with `android_main`. It's a composition root like `mapsloth-app` with:
  - Android paths: the app's internal data dir for the library, recovery and prefabs, and `/storage/emulated/0/Documents/MapSloth` for maps and packs;
  - no keyring (`secrets: None`);
  - no MCP server.
- **Slint:** 1.18.1 with `backend-android-activity-06`. On Android, Slint renders with **Skia on OpenGL ES**, not FemtoVG. FemtoVG isn't available there.
- **Changes to desktop code:** the only one is that `run()` skips the FemtoVG `BackendSelector` on Android.
- **`rfd`:** it has no Android backend, so it's replaced through `[patch.crates-io]` in the spike's workspace with `rfd-stub`:
  - its pickers answer from the shared folder;
  - message dialogs are logged and answered Yes or Ok.

  The desktop `Cargo.toml` is untouched.
- **Other dependencies:** `keyring`, `rodio`, `rusqlite` (bundled), `ring` and `image` all compile for `aarch64-linux-android` unchanged.
- **Build:** `cargo-apk` (Slint's recommendation) with NDK 27, signed with the Android debug keystore: `build-apk.sh`.
- **Permission:** all-files access granted with `adb shell appops set app.mapsloth.spike MANAGE_EXTERNAL_STORAGE allow`.

## Results

| Question | Result |
|---|---|
| Slint's Android backend | Runs the full `MainWindow`: docks, menus, library, inspector, dialogs, theme, fonts. Its code still has `todo!()`s (see *Blockers*). |
| Map renderer (GL underlay) | **Works unchanged.** Skia clears the frame, then calls `BeforeRendering`, then draws the UI on top, the same order as FemtoVG. The GLSL `300 es` path works. Walls, doors, lights with darkness, portals, the grid, asset textures and the legend all draw correctly. Skia doesn't reset its GL state cache after our draw, but no glitches showed. |
| Frame rate | **60 fps panning** (median and p90 16.7 ms per frame), both on a small map (57 objects) and on `village_square_raided` (629 objects on the ground level, 4 levels). Measured with `dumpsys SurfaceFlinger --latency`. Many of that map's assets weren't on the tablet and drew as placeholders, so a fully textured large map is still to measure. |
| Memory | About 610 MB in all (PSS), about 495 MB of it GL allocations, with two FA packs indexed and the large map open. That fits easily in 3.8 GB. |
| Packs in place | **Works.** Two FA packs (400 MB, 14,418 assets) indexed from `Documents/MapSloth/packs` in **under 10 s**. Thumbnails and the File row (pack path, path inside) work. |
| Pen (stylus events) | **Works for taps and drags:** a wall was drawn with stylus taps (`input stylus tap`), selected afterwards as on desktop. Hover arrives as pointer moves. |
| Pen pressure | **Not reachable.** Slint's `PointerEvent` has no pressure or tool type, and `init_with_event_listener` only gets lifecycle events, not input. Getting it means patching Slint's Android backend or asking upstream. |
| Two-finger pan and zoom | **There's a way, not tried:** Slint 1.18 turns two touches into pinch and rotation gestures (`TouchState`) for the `ScaleRotateGestureHandler` element. The map area doesn't use it yet. adb can't inject multi-touch, so this needs a hands-on try. |
| On-screen keyboard | **Works:** tapping a text field opens Samsung's keyboard, typing arrives, and the dock scrolls the field above the keyboard. |
| Backgrounding (Home) | **Works:** the GL surface is torn down and set up again (`RenderingTeardown` / `RenderingSetup`), and the map is drawn again. |
| Killed in the background | **Works:** the autosave recovery copy is offered at the next start and restores the edits. |
| Exporting and baking | Not measured. The Export button sits under the status bar (see *Blockers*). |

## Blockers and gaps (for a real port)
1. **Mouse-wheel crash:** Slint 1.18's Android backend has `MotionAction::Scroll => todo!()` (`androidwindowadapter.rs:443`). A mouse wheel or touchpad scroll (Bluetooth mouse, Samsung DeX) panics, and Android closes the window. Fingers and the pen never send it. This needs a fix upstream, or a patched backend.
2. **Back button closes the activity.** It runs `android_main` again in the same process, which reloads the map from disk. Unsaved edits survive only through the 30 s autosave. Back has to be caught (Esc / undo / a menu), and the document must survive the activity being recreated.
3. **Under the system bars:** the window draws behind the status bar and the taskbar. The menu bar and the Export button sit under the clock and status icons, and the status line sits under the taskbar. This needs the insets applied (Slint's safe area, or a fullscreen / immersive window).
4. **Missing glyphs:** a few UI symbols (fold arrows, ⋮) show as boxes on Skia. Our bundled fonts lack them, and FemtoVG on desktop finds them through system fallback. Use SVG icons or bundle a symbol font.
5. **Keyboard on start:** after the activity is recreated, the keyboard opens without a text field being tapped. Focus is restored to a text field.
6. **No pen pressure** (above). Brushes keep their slider strength.
7. **File access:** all-files access works for sideloading. Google Play would refuse it, which was accepted.
8. **Desktop UI on a tablet:** usable with the pen (about 1330×800 logical px), but the keyboard shortcuts, modifier keys (Shift, Ctrl, Alt + wheel) and hover hints have no touch equivalent. That's the tablet UI's job (ADR-0059).

## Verdict
**Go, for a real port behind an ADR.** The core, the renderer, the file format, the asset store and the UI all run unchanged and fast on a mid-range tablet. What's missing is the platform layer:
- the back button and lifecycle;
- system-bar insets;
- file dialogs (the Storage Access Framework, or the shared folder as here);
- secrets;
- a scroll-event fix in Slint.

Then the tablet UI on top: touch equivalents for modifiers, pinch zoom, a layout for 10" screens.

The real port's plan should start with:
1. the Slint upstream status of `Scroll` and back handling;
2. `ScaleRotateGestureHandler` on the map;
3. an ADR extending ADR-0013 (platforms) with Android, built with cargo-apk in CI.

## Decision after the spike (2026-12-19)
The spike shows Slint on Android works. But Android won't be built on Slint's Android backend. Instead, MapSloth gets a **native Android UI (Kotlin, Jetpack Compose, Material 3)** over the shared Rust core. Two reasons:
- Slint's backend gaps (the scroll `todo!()`, no pen pressure, the back button) would leave the app depending on Slint releasing fixes. The project owner doesn't want to depend on that or keep a fork.
- The app should feel natural to Android users: system back, file picker, share sheet, printing, keyboard, insets, the full stylus API (pressure, tilt, palm rejection).

What the spike proved carries over:
- the Rust core, the asset index in place, the file format;
- the GL renderer drawing into an Android GLES surface at 60 fps.

Only the UI layer changes. The plan:
- a toolkit-independent `mapsloth-session` crate shared by the Slint desktop UI and the Compose tablet UI;
- strict UI parity enforced by architecture tests;
- APKs on GitHub releases.

It's recorded in the ADRs following this spike.
