//! OpenGL ES functions for the renderer, from the system's EGL.

use std::ffi::{CStr, c_void};

#[cfg(target_os = "android")]
#[link(name = "EGL")]
unsafe extern "C" {
    fn eglGetProcAddress(name: *const std::ffi::c_char) -> *const c_void;
}

/// The address of GL function `name` in the current context (Android's
/// EGL resolves core functions too, `EGL_KHR_get_all_proc_addresses`).
#[cfg(target_os = "android")]
pub fn proc_address(name: &CStr) -> *const c_void {
    // SAFETY: `name` is a valid NUL-terminated string for the call's
    // duration; eglGetProcAddress only reads it and has no other
    // preconditions (it returns null for unknown names).
    unsafe { eglGetProcAddress(name.as_ptr()) }
}

/// No GL outside Android (host builds run the bridge's tests only).
#[cfg(not(target_os = "android"))]
pub fn proc_address(_name: &CStr) -> *const c_void {
    std::ptr::null()
}
