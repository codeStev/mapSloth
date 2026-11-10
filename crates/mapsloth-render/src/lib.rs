//! Driven adapter: OpenGL map renderer behind the Viewport port.
//!
//! Draws the map background with a per-pixel grid, then all objects in one
//! instanced draw call. Instance data is rebuilt only when the scene state
//! changes (ADR-0014, ADR-0021).

mod gl;
pub mod instances;

use std::ffi::{CStr, c_void};

use mapsloth_application::ports::{Viewport, ViewportFrame};

/// OpenGL implementation of the [`Viewport`] port.
#[derive(Default)]
pub struct GlViewport {
    gpu: Option<gl::Gpu>,
    /// Scene state the uploaded instances belong to.
    uploaded: Option<(u64, u64)>,
    /// Scene and selection state the uploaded outlines belong to.
    uploaded_selection: Option<((u64, u64), u64)>,
}

impl Viewport for GlViewport {
    fn init(&mut self, get_proc_address: &dyn Fn(&CStr) -> *const c_void) -> Result<(), String> {
        // SAFETY: the UI calls `init` with the window's GL context current
        // (contract of the `Viewport` port).
        self.gpu = Some(unsafe { gl::Gpu::new(get_proc_address)? });
        self.uploaded = None;
        self.uploaded_selection = None;
        Ok(())
    }

    fn render(&mut self, frame: &ViewportFrame) {
        let Some(gpu) = self.gpu.as_mut() else { return };
        // SAFETY: as in `init`, the context is current during `render`.
        unsafe {
            if self.uploaded != Some(frame.scene_state) {
                gpu.upload_objects(&instances::object_instances(frame.scene));
                self.uploaded = Some(frame.scene_state);
            }
            let selection_state = (frame.scene_state, frame.selection_state);
            if self.uploaded_selection != Some(selection_state) {
                gpu.upload_selection(&instances::selection_instances(
                    frame.scene,
                    frame.selection,
                ));
                self.uploaded_selection = Some(selection_state);
            }
            gpu.draw(frame);
        }
    }

    fn release(&mut self) {
        if let Some(gpu) = self.gpu.take() {
            // SAFETY: called while the context is still current.
            unsafe { gpu.delete() };
        }
    }
}
