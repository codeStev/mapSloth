# 0058. No vsync wait in the buffer swap on Wayland

- Status: Accepted (accepted by the project owner on 2026-12-02)
- Date: 2026-12-02

## Context
MapSloth 0.1.1 froze for good on Linux (KDE Plasma, Wayland, NVIDIA 615) after the screen was locked, the display went off and the screen was unlocked again. The window stayed black or stale, input, autosave and MCP tool calls hung; the process used no CPU.

The main thread hung in `poll()` inside the driver, not in winit's event loop (`epoll_wait`): Slint 1.18 sets a swap interval of 1 on its OpenGL surface (`i-slint-backend-winit`, `renderer/femtovg/glcontext.rs`). On Wayland, NVIDIA's EGL then blocks inside `eglSwapBuffers` until the compositor answers the previous frame. While the screen is locked with the display off, the compositor doesn't answer; after the display came back (which for the driver looks like a monitor being unplugged and plugged in again), the answer stayed lost and the swap never returned. Everything on the main thread – rendering, input, the autosave timer, MCP calls (`Host::call`) – waited with it.

Winit already paces redraws on Wayland by itself: Slint calls `pre_present_notify` before every swap, winit then asks for a frame callback and delivers the next `RedrawRequested` only after it came. The blocking swap adds nothing on Wayland but the risk of a hang. On X11 and Windows nothing but the swap paces redraws.

Slint offers no setting for the swap interval. It hands the rendering notifier a `get_proc_address` that resolves EGL functions too, with the window's context current at `RenderingSetup`.

## Decision
- **On Wayland, MapSloth sets the swap interval to 0** (`eglSwapInterval(eglGetCurrentDisplay(), 0)`) once at `RenderingSetup`, before the map renderer starts (`mapsloth-ui-slint`, `vsync.rs`). Frames stay at the display's rate through winit's frame callbacks.
- **Elsewhere vsync stays on.** X11 uses GLX here (no `eglSwapInterval` call happens), Windows WGL; there the swap is the only pacing.
- **Wayland is recognised by the window handle**: Slint's `raw-window-handle-06` feature gives the window's handle; `RawWindowHandle::Wayland` means Wayland. Environment variables (`WAYLAND_DISPLAY`) would guess wrong when a backend is forced (`SLINT_BACKEND`, winit's own choice).
- **`raw-window-handle` 0.6** becomes a direct dependency of `mapsloth-ui-slint` (pre-1.0, so this ADR per [0018](0018-dependency-policy.md)). It is the ecosystem's standard window-handle crate (winit, glutin, wgpu, Slint, SDL bindings) and already in the dependency tree through Slint and winit, so nothing new is built or downloaded. MIT/Apache-2.0/Zlib.
- `mapsloth-ui-slint` gets one `unsafe` block (calling the two EGL functions), documented like the renderer's.
- The upstream fix belongs to Slint (a setting for the swap interval, or no vsync wait on Wayland); once it exists, this workaround goes.

## Consequences
- A lost frame answer can no longer hang the main thread: at worst winit holds the next redraw until the compositor answers again, while input, autosave, saving and MCP keep working.
- Frames are no longer synchronised by the driver on Wayland; the compositor shows each committed buffer at its next refresh, so there is no tearing (Wayland compositors never tear unless a client asks).
- The swap interval is no longer only Slint's business. A Slint update that changes how the surface is set up must be checked against this (the call is skipped silently if the EGL functions can't be resolved).
