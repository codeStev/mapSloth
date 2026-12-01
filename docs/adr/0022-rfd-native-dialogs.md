# 0022. Native file and message dialogs via `rfd`

- Status: Accepted
- Date: 2026-11-10

## Context
Opening and saving maps needs native file dialogs, and unsaved changes need a confirmation dialog. Slint ([0015](0015-ui-toolkit.md)) has no native file dialog. Per [0018](0018-dependency-policy.md), a pre-1.0 library needs an ADR.

## Decision
Use [`rfd`](https://crates.io/crates/rfd) (Rust File Dialog) in `mapsloth-ui-slint` only:
- It's the ecosystem's standard for native dialogs, used by many egui, Slint and Bevy applications.
- **Linux:** default features use the XDG desktop portal over D-Bus with a small blocking executor (no async runtime, no GTK). That gives the desktop's own dialog on KDE and GNOME, sandbox-friendly.
- **Windows:** native Win32 common dialogs. **macOS:** native `NSOpenPanel`.

The synchronous API is used from UI callbacks. The dialogs are modal, so blocking the event loop while one is open is acceptable.

## Consequences
- Native look and behaviour on every platform at no extra toolkit cost.
- On Linux, file dialogs need a running xdg-desktop-portal (standard on KDE, GNOME and most desktops).
