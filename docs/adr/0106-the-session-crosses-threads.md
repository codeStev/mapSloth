# 0106. The session crosses threads

- Status: Proposed
- Date: 2026-12-20
- Amends: [0036](0036-tool-interface.md) (the `Tool` trait), [0098](0098-a-session-layer-shared-by-the-uis.md)

## Context
On the desktop the session lives on Slint's UI thread and never leaves it. The Android bridge ([0101](0101-uniffi-for-the-kotlin-bridge.md)) has two callers: the Compose UI sends intents and reads view state from the main thread, and the map is drawn from the `GLSurfaceView`'s GL thread, where the GL context is current. UniFFI objects must be `Send + Sync`, so the bridge keeps the session behind a `Mutex`, which needs the session to be `Send`.

It wasn't: some ports, the `Tool` plugin trait and the domain's `Command` had no `Send` bound, though every implementation already was.

## Considered Options
1. **`Send` bounds on what the session holds**, and the bridge locks one `Mutex` per call.
2. A session thread that owns it, with calls sent over a channel: every read becomes a round trip, and the GL thread still needs the scene to draw.
3. Doing all session work on the GL thread (`GLSurfaceView.queueEvent`): reads from Compose would block on frames.

## Decision
Option 1.
- **`Send`:** `Command`, `Tool`, `RecoveryStore`, `IdGenerator`, `AssetLibrary` and `SettingsStore`.
- **`Send + Sync`:** `SceneRepository` and `PrefabStore`, which are shared through `Arc`.
- The session crate asserts at compile time that `Session` is `Send`.
- The asset lookup the map draws with (sizes and decoded textures) moves from the desktop UI into the session (`mapsloth_session::Assets`), so both UIs use the same one.

## Consequences
- Plugins (tools now, WASM tools later) must be `Send`; state shared inside a tool uses `Arc`/`Mutex` instead of `Rc`/`RefCell`.
- The lock is held only for one call; drawing and intents take turns.
