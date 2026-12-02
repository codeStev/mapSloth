//! Turns off vsync in `eglSwapBuffers` on Wayland (ADR-0058).
//!
//! Slint asks for a swap interval of 1. On Wayland, NVIDIA's EGL then
//! blocks inside `eglSwapBuffers` until the compositor answers the last
//! frame. A locked screen with the display off doesn't answer, and after
//! the display came back the answer could stay lost: the main thread, and
//! with it input, autosave and MCP, hung for good. With interval 0 the
//! swap returns at once; winit still paces redraws by the compositor's
//! frame callbacks (Slint calls `pre_present_notify` before every swap),
//! so the frame rate stays at the display's.

use std::ffi::{CStr, c_void};

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::ComponentHandle;

use crate::MainWindow;

type EglDisplay = *mut c_void;
type GetCurrentDisplay = unsafe extern "system" fn() -> EglDisplay;
type SwapInterval = unsafe extern "system" fn(EglDisplay, i32) -> u32;

/// Sets the current EGL surface's swap interval to 0 if the window is a
/// Wayland window. Call while the window's context is current (the
/// rendering notifier's `RenderingSetup`). Elsewhere (X11, Windows)
/// nothing paces redraws but the swap, so vsync stays on.
pub fn stop_waiting_on_wayland(ui: &MainWindow, get_proc_address: &dyn Fn(&CStr) -> *const c_void) {
    if !is_wayland(ui) {
        return;
    }
    let get_display = get_proc_address(c"eglGetCurrentDisplay");
    let swap_interval = get_proc_address(c"eglSwapInterval");
    if get_display.is_null() || swap_interval.is_null() {
        return;
    }
    // SAFETY: both pointers are non-null and were resolved by the
    // context's own EGL loader under these names; the transmuted types
    // are their EGL 1.4 signatures (`EGLDisplay eglGetCurrentDisplay(void)`,
    // `EGLBoolean eglSwapInterval(EGLDisplay, EGLint)`). Called on the
    // rendering thread with the window's context current, as EGL requires.
    unsafe {
        let get_display: GetCurrentDisplay = std::mem::transmute(get_display);
        let swap_interval: SwapInterval = std::mem::transmute(swap_interval);
        let display = get_display();
        if !display.is_null() {
            swap_interval(display, 0);
        }
    }
}

fn is_wayland(ui: &MainWindow) -> bool {
    let handle = ui.window().window_handle();
    handle
        .window_handle()
        .is_ok_and(|h| matches!(h.as_raw(), RawWindowHandle::Wayland(_)))
}
