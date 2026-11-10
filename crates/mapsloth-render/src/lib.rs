//! Driven adapter: OpenGL map renderer behind the Viewport port.
//!
//! Draws the map background, floor fills, a per-pixel grid, then all
//! objects in one instanced draw call, textured from a texture array that streams asset
//! images in as they're decoded (ADR-0014, ADR-0021).

mod atlas;
pub mod fills;
mod gl;
pub mod instances;
pub mod lights;

use std::{
    collections::HashSet,
    ffi::{CStr, c_void},
};

use mapsloth_application::ports::{Viewport, ViewportFrame};

/// Texture uploads per frame; more wait for the next frame.
const UPLOADS_PER_FRAME: usize = 24;

/// The vision origin's bits (`None` = off), to notice when it moves.
type VisionKey = Option<(u64, u64)>;

/// OpenGL implementation of the [`Viewport`] port.
#[derive(Default)]
pub struct GlViewport {
    gpu: Option<gl::Gpu>,
    atlas: atlas::Atlas,
    /// (scene state, atlas revision) the uploaded instances belong to.
    uploaded: Option<((u64, u64), u64)>,
    /// (scene state, selection state) the uploaded outlines belong to.
    uploaded_selection: Option<((u64, u64), u64)>,
    /// (scene state, origin) the uploaded vision area belongs to.
    uploaded_vision: Option<((u64, u64), VisionKey)>,
}

impl Viewport for GlViewport {
    fn init(&mut self, get_proc_address: &dyn Fn(&CStr) -> *const c_void) -> Result<(), String> {
        // SAFETY: the UI calls `init` with the window's GL context current
        // (contract of the `Viewport` port).
        self.gpu = Some(unsafe { gl::Gpu::new(get_proc_address)? });
        self.atlas = atlas::Atlas::default();
        self.uploaded = None;
        self.uploaded_selection = None;
        self.uploaded_vision = None;
        Ok(())
    }

    fn render(&mut self, frame: &ViewportFrame) -> bool {
        let Some(gpu) = self.gpu.as_mut() else {
            return false;
        };
        // Stream in textures of visible assets, within a per-frame budget.
        self.atlas.begin_frame();
        let mut seen = HashSet::new();
        let (mut uploads, mut more) = (0, false);
        let fill_textures = frame.scene.visible_fills().map(|f| &f.texture);
        let object_assets = frame.scene.visible_objects().map(|o| &o.asset);
        for hash in fill_textures.chain(object_assets) {
            if !seen.insert(hash) || self.atlas.touch(hash).is_some() {
                continue;
            }
            let Some(image) = frame.assets.texture(hash) else {
                continue;
            };
            if uploads == UPLOADS_PER_FRAME {
                more = true;
                continue;
            }
            if let Some(slot) = self.atlas.allocate(hash.clone(), image.width, image.height) {
                // SAFETY: the context is current during `render`.
                unsafe { gpu.upload_tile(slot, &image) };
                uploads += 1;
            }
        }

        // SAFETY: as above.
        unsafe {
            let state = (frame.scene_state, self.atlas.revision());
            if self.uploaded != Some(state) {
                let atlas = &self.atlas;
                let mut objects =
                    instances::object_instances(frame.scene, frame.assets, &|h| atlas.get(h));
                objects.extend(instances::wall_instances(frame.scene));
                objects.extend(instances::door_instances(frame.scene));
                objects.extend(instances::light_markers(frame.scene));
                gpu.upload_lights(&lights::light_vertices(frame.scene));
                gpu.upload_objects(&objects);
                gpu.upload_fills(&fills::fill_vertices(frame.scene, frame.assets, &|h| {
                    atlas.get(h)
                }));
                self.uploaded = Some(state);
            }
            let vision_key = frame.vision_from.map(|p| (p.x.to_bits(), p.y.to_bits()));
            if self.uploaded_vision != Some((frame.scene_state, vision_key)) {
                let data = frame
                    .vision_from
                    .map(|origin| lights::vision_vertices(frame.scene, origin))
                    .unwrap_or_default();
                gpu.upload_vision(&data);
                self.uploaded_vision = Some((frame.scene_state, vision_key));
            }
            let selection_state = (frame.scene_state, frame.selection_state);
            if self.uploaded_selection != Some(selection_state) {
                gpu.upload_selection(&instances::selection_instances(
                    frame.scene,
                    frame.assets,
                    frame.selection,
                ));
                self.uploaded_selection = Some(selection_state);
            }
            gpu.draw(frame);
        }
        more
    }

    fn release(&mut self) {
        if let Some(gpu) = self.gpu.take() {
            // SAFETY: called while the context is still current.
            unsafe { gpu.delete() };
        }
    }
}
