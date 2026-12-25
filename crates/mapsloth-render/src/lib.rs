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
    collections::{HashMap, HashSet},
    ffi::{CStr, c_void},
    sync::Arc,
    time::Instant,
};

use mapsloth_application::{
    art::{self, DoorPreview},
    layers,
    ports::{
        ASSET_PIXELS_PER_CELL, AssetLookup, DecodedImage, Marks, Viewport, ViewportError,
        ViewportFrame,
    },
    terrain, walls,
};
use mapsloth_domain::{
    scene::ContentHash,
    terrain::{MAX_SLOTS, Terrain},
};

/// Texture uploads per frame; more wait for the next frame.
const UPLOADS_PER_FRAME: usize = 24;

/// The vision origin's bits (`None` = off), to notice when it moves.
type VisionKey = Option<(u64, u64)>;

/// (scene state, atlas revision): what uploaded scene data belongs to.
type UploadState = ((u64, u64), u64);

/// OpenGL implementation of the [`Viewport`] port.
#[derive(Default)]
pub struct GlViewport {
    gpu: Option<gl::Gpu>,
    atlas: atlas::Atlas,
    /// (scene state, atlas revision) the uploaded instances belong to.
    uploaded: Option<UploadState>,
    /// (scene state and atlas revision, previewed door) the uploaded door
    /// and portal images belong to.
    uploaded_art: Option<(UploadState, Option<DoorPreview>)>,
    /// (scene state, selection state) the uploaded outlines belong to.
    uploaded_selection: Option<((u64, u64), u64)>,
    /// (scene state, marks shown) the uploaded marks belong to.
    uploaded_marks: Option<((u64, u64), Marks)>,
    /// Scene state the uploaded terrain weights belong to.
    uploaded_terrain: Option<(u64, u64)>,
    /// (scene state, origin) the uploaded vision area belongs to.
    uploaded_vision: Option<((u64, u64), VisionKey)>,
    /// Scene state the uploaded liquid mask belongs to.
    uploaded_fluids: Option<(u64, u64)>,
    /// Revision of the uploaded image of the levels below.
    uploaded_underlay: Option<u64>,
    /// When rendering started, for animating liquids.
    started: Option<Instant>,
    /// Visible part of terrain slot textures (objects lose their
    /// transparent border so they tile without gaps).
    visible_parts: HashMap<ContentHash, [f64; 4]>,
}

impl Viewport for GlViewport {
    fn init(
        &mut self,
        get_proc_address: &dyn Fn(&CStr) -> *const c_void,
    ) -> Result<(), ViewportError> {
        // SAFETY: the UI calls `init` with the window's GL context current
        // (contract of the `Viewport` port).
        let gpu = unsafe { gl::Gpu::new(get_proc_address) }.map_err(|e| match e {
            gl::GpuError::Shader(log) => ViewportError::Shader(log),
            gl::GpuError::Resources(e) => ViewportError::Resources(e),
        })?;
        self.gpu = Some(gpu);
        self.atlas = atlas::Atlas::default();
        self.uploaded = None;
        self.uploaded_art = None;
        self.uploaded_selection = None;
        self.uploaded_marks = None;
        self.uploaded_vision = None;
        self.uploaded_terrain = None;
        self.uploaded_fluids = None;
        self.uploaded_underlay = None;
        Ok(())
    }

    fn render(&mut self, frame: &ViewportFrame) -> bool {
        let Some(gpu) = self.gpu.as_mut() else {
            return false;
        };
        // SAFETY: the UI calls `render` with the context current (contract
        // of the `Viewport` port); everything below only draws with it.
        unsafe {
            let more = stream_textures(&mut self.atlas, gpu, frame);
            let state = (frame.scene_state, self.atlas.revision());
            if self.uploaded != Some(state) {
                upload_scene(gpu, &self.atlas, frame);
                self.uploaded = Some(state);
            }
            if self.uploaded_art != Some((state, frame.door_preview)) {
                upload_art(gpu, &self.atlas, frame);
                self.uploaded_art = Some((state, frame.door_preview));
            }
            if self.uploaded_fluids != Some(frame.scene_state) {
                // The ground's liquids, then each layer's (ADR-0123).
                let on = frame.scene.layers.iter().map(|l| Some(l.id));
                let masks: Vec<_> = std::iter::once(None)
                    .chain(on)
                    .map(|layer| fills::fluid_mask(frame.scene, layer))
                    .collect();
                if let Err(e) = gpu.upload_fluids(&masks) {
                    eprintln!("mapsloth: liquids: {e}");
                }
                self.uploaded_fluids = Some(frame.scene_state);
            }
            if let Some(u) = frame.underlay
                && self.uploaded_underlay != Some(u.revision)
            {
                gpu.upload_underlay(u.image);
                self.uploaded_underlay = Some(u.revision);
            }
            gpu.show_underlay(frame.underlay.is_some());
            let started = *self.started.get_or_insert_with(Instant::now);
            gpu.set_time(started.elapsed().as_secs_f32());
            if self.uploaded_terrain != Some(frame.scene_state) {
                if let Some(t) = frame.scene.terrain.as_ref() {
                    gpu.upload_terrain_weights(t.width, t.height, t.slot_count(), &t.weights);
                }
                let sheets = frame
                    .scene
                    .layers
                    .iter()
                    .flat_map(|l| terrain::sheets(frame.scene, l.id));
                for (k, (_, p)) in sheets.enumerate() {
                    let t = &p.terrain;
                    gpu.upload_paint_weights(k, t.width, t.height, t.slot_count(), &t.weights);
                }
                self.uploaded_terrain = Some(frame.scene_state);
            }
            remember_visible_parts(&mut self.visible_parts, frame);
            gpu.set_terrain(
                frame
                    .scene
                    .terrain
                    .as_ref()
                    .filter(|t| t.is_used())
                    .map(|t| terrain_slots(t, frame.assets, &self.atlas, &self.visible_parts)),
            );
            // Paint sheets on visible layers, at their opacity, between the
            // objects (ADR-0056); weight maps numbered as uploaded above.
            let mut weights = 0;
            let paints = frame
                .scene
                .layers
                .iter()
                .map(|layer| {
                    terrain::sheets(frame.scene, layer.id)
                        .into_iter()
                        .map(|(after, p)| {
                            weights += 1;
                            gl::PaintSlots {
                                slots: terrain_slots(
                                    &p.terrain,
                                    frame.assets,
                                    &self.atlas,
                                    &self.visible_parts,
                                ),
                                opacity: layer.opacity as f32,
                                after,
                                weights: weights - 1,
                            }
                        })
                        .filter(|_| layer.visible)
                        .collect()
                })
                .collect();
            gpu.set_paints(paints);
            let vision_key = frame.vision_from.map(|p| (p.x.to_bits(), p.y.to_bits()));
            if self.uploaded_vision != Some((frame.scene_state, vision_key)) {
                let data = frame
                    .vision_from
                    .map(|origin| lights::vision_vertices(frame.scene, origin))
                    .unwrap_or_default();
                gpu.upload_vision(&data);
                self.uploaded_vision = Some((frame.scene_state, vision_key));
            }
            if self.uploaded_marks != Some((frame.scene_state, frame.marks)) {
                gpu.upload_marks(&marks(frame));
                self.uploaded_marks = Some((frame.scene_state, frame.marks));
            }
            let selection_state = (frame.scene_state, frame.selection_state);
            if self.uploaded_selection != Some(selection_state) {
                let mut clips = Vec::new();
                let data = instances::selection_instances(
                    frame.scene,
                    frame.assets,
                    frame.selection,
                    &mut clips,
                );
                gpu.upload_selection(&data, &clips);
                self.uploaded_selection = Some(selection_state);
            }
            gpu.draw(frame);
            // Liquids and animated lights in the light preview move: keep
            // drawing while there are any.
            more || !frame.scene.fluids.is_empty()
                || (frame.light_preview && lights::animated(frame.scene))
        }
    }

    fn release(&mut self) {
        if let Some(gpu) = self.gpu.take() {
            // SAFETY: called while the context is still current.
            unsafe { gpu.delete() };
        }
    }
}

/// Streams in textures of visible assets, within a per-frame budget.
/// Returns `true` if more are waiting.
///
/// # Safety
/// The GL context must be current.
unsafe fn stream_textures(
    atlas: &mut atlas::Atlas,
    gpu: &mut gl::Gpu,
    frame: &ViewportFrame,
) -> bool {
    atlas.begin_frame();
    // Door and portal images (ADR-0066); outlive `seen`, which borrows them.
    let art = art::placed(frame.scene, frame.assets, true, frame.door_preview);
    // The end pieces of wall textures (ADR-0133).
    let styles = frame.scene.level_walls().filter_map(|w| w.style.as_ref());
    let wall_ends: HashSet<ContentHash> = styles.filter_map(|s| frame.assets.wall_end(s)).collect();
    let mut seen = HashSet::new();
    let (mut uploads, mut more) = (0, false);
    let terrain_textures = splat_textures(frame);
    // Repeated over the map: loaded in detail (ADR-0133).
    let repeated = terrain_textures
        .chain(frame.scene.visible_fills().map(|f| &f.texture))
        .chain(
            frame
                .scene
                .paths
                .iter()
                .filter(|p| frame.scene.is_shown(p.layer))
                .map(|p| &p.texture),
        )
        .chain(frame.scene.level_walls().filter_map(|w| w.style.as_ref()));
    let object_assets = frame.scene.visible_objects().map(|o| &o.asset);
    let art_assets = art.iter().map(|o| &o.asset).chain(&wall_ends);
    let single = object_assets.chain(art_assets);
    for (hash, detail) in repeated
        .map(|h| (h, true))
        .chain(single.map(|h| (h, false)))
    {
        if !seen.insert(hash) || atlas.touch(hash).is_some() {
            continue;
        }
        let image = if detail {
            detailed(frame.assets, hash)
        } else {
            frame.assets.texture(hash)
        };
        let Some(image) = image else {
            continue;
        };
        if uploads == UPLOADS_PER_FRAME {
            more = true;
            continue;
        }
        // No room for the detail: the plain image has to do.
        let placed = atlas
            .allocate(hash.clone(), image.width, image.height)
            .map(|slot| (slot, image))
            .or_else(|| {
                let image = frame.assets.texture(hash).filter(|_| detail)?;
                let slot = atlas.allocate(hash.clone(), image.width, image.height)?;
                Some((slot, image))
            });
        if let Some((slot, image)) = placed {
            // SAFETY: the context is current (this function's contract).
            unsafe { gpu.upload_tile(slot, &image) };
            uploads += 1;
        }
    }
    more
}

/// A repeated texture as sharp as the atlas keeps it (ADR-0133).
fn detailed(assets: &dyn AssetLookup, hash: &ContentHash) -> Option<Arc<DecodedImage>> {
    let size = assets.base_size(hash);
    let side = atlas::detail_side(
        size.x * ASSET_PIXELS_PER_CELL,
        size.y * ASSET_PIXELS_PER_CELL,
    );
    assets.detailed_texture(hash, side)
}

/// The editor's marks the frame asks for (wall lines, doors, lights).
fn marks(frame: &ViewportFrame) -> Vec<f32> {
    let mut marks = Vec::new();
    if frame.marks.walls {
        marks.extend(instances::wall_instances(frame.scene));
        marks.extend(instances::door_instances(frame.scene));
    }
    if frame.marks.lights {
        marks.extend(instances::light_markers(frame.scene));
    }
    marks
}

/// Uploads the door and portal images (ADR-0066), a previewed door part-way
/// open (ADR-0069).
///
/// # Safety
/// The GL context must be current.
unsafe fn upload_art(gpu: &mut gl::Gpu, atlas: &atlas::Atlas, frame: &ViewportFrame) {
    let walls = walls::level_art(frame.scene, frame.assets);
    let doors = art::placed(frame.scene, frame.assets, true, frame.door_preview);
    let ends = walls.into_iter().flat_map(|w| w.ends);
    let art: Vec<_> = ends.chain(doors).collect();
    let mut clips = Vec::new();
    let data = instances::art_instances(&art, frame.assets, &|h| atlas.get(h), &mut clips);
    // SAFETY: the context is current (this function's contract).
    if let Err(e) = unsafe { gpu.upload_art(&data, &clips) } {
        eprintln!("mapsloth: door and portal images: {e}");
    }
}

/// Uploads what changes with the scene or the atlas: layers (fills, paths
/// and objects), lights, wall art and the ground's paths.
///
/// # Safety
/// The GL context must be current.
unsafe fn upload_scene(gpu: &mut gl::Gpu, atlas: &atlas::Atlas, frame: &ViewportFrame) {
    let plan = layers::draw_plan(frame.scene);
    let mut clips = Vec::new();
    let data: Vec<gl::LayerData> = frame
        .scene
        .layers
        .iter()
        .map(|layer| gl::LayerData {
            fills: fills::fill_vertices(frame.scene, layer, frame.assets, &|h| atlas.get(h)),
            paths: fills::path_vertices(frame.scene, Some(layer.id), frame.assets, &|h| {
                atlas.get(h)
            }),
            objects: instances::object_instances(
                frame.scene,
                layer,
                frame.assets,
                &|h| atlas.get(h),
                &mut clips,
            ),
        })
        .collect();
    let walls = walls::level_art(frame.scene, frame.assets);
    // SAFETY: the context is current (this function's contract).
    unsafe {
        if let Err(e) = gpu.upload_layers(&data, &clips, plan.ground, plan.walls_before) {
            eprintln!("mapsloth: layer buffers: {e}");
        }
        gpu.upload_lights(&lights::light_vertices(frame.scene));
        gpu.upload_walls(&fills::wall_vertices(&walls, frame.assets, &|h| {
            atlas.get(h)
        }));
        gpu.upload_paths(&fills::path_vertices(
            frame.scene,
            None,
            frame.assets,
            &|h| atlas.get(h),
        ));
    }
}

/// The slot textures of the terrain and of the layers' paint.
fn splat_textures<'a>(frame: &'a ViewportFrame) -> impl Iterator<Item = &'a ContentHash> {
    frame
        .scene
        .terrain
        .iter()
        .chain(frame.scene.paints.iter().map(|p| &p.terrain))
        .flat_map(|t| t.slots.iter().flatten())
}

/// Measures the visible part of terrain slot textures not seen before
/// (objects used as terrain lose their transparent border, ADR-0050).
fn remember_visible_parts(parts: &mut HashMap<ContentHash, [f64; 4]>, frame: &ViewportFrame) {
    for hash in splat_textures(frame) {
        if !parts.contains_key(hash)
            && let Some(image) = frame.assets.texture(hash)
        {
            parts.insert(hash.clone(), terrain::visible_part(&image));
        }
    }
}

/// Where each terrain slot's texture is in the atlas, how large it tiles
/// and its plain colour (premultiplied); slots without an uploaded texture
/// get layer -1 and show their colour.
fn terrain_slots(
    t: &Terrain,
    assets: &dyn AssetLookup,
    atlas: &atlas::Atlas,
    parts: &HashMap<ContentHash, [f64; 4]>,
) -> gl::TerrainSlots {
    let n = t.slot_count().min(MAX_SLOTS);
    let mut slots = gl::TerrainSlots {
        uv: vec![0.0; n * 4],
        layer: vec![-1.0; n],
        tile: vec![1.0; n * 2],
        color: t
            .colors
            .iter()
            .take(n)
            .flat_map(|c| {
                let [r, g, b, a] = c.map_or([0.0; 4], |c| {
                    [c.r, c.g, c.b, c.a].map(|v| f32::from(v) / 255.0)
                });
                [r * a, g * a, b * a, a]
            })
            .collect(),
        samples: [t.width as f32, t.height as f32],
        samples_per_cell: t.samples_per_cell as f32,
    };
    for (i, hash) in t.slots.iter().enumerate().take(n) {
        let Some(hash) = hash else { continue };
        let base = assets.base_size(hash);
        let part = parts.get(hash).copied().unwrap_or([0.0, 0.0, 1.0, 1.0]);
        let (pw, ph) = (part[2] - part[0], part[3] - part[1]);
        slots.tile[i * 2] = (base.x * pw * t.scales[i]).max(0.01) as f32;
        slots.tile[i * 2 + 1] = (base.y * ph * t.scales[i]).max(0.01) as f32;
        if let Some(s) = atlas.get(hash) {
            let size = [s.uv_max[0] - s.uv_min[0], s.uv_max[1] - s.uv_min[1]];
            slots.uv[i * 4..i * 4 + 4].copy_from_slice(&[
                s.uv_min[0] + size[0] * part[0] as f32,
                s.uv_min[1] + size[1] * part[1] as f32,
                size[0] * pw as f32,
                size[1] * ph as f32,
            ]);
            slots.layer[i] = s.layer;
        }
    }
    slots
}

#[cfg(test)]
mod tests {
    use mapsloth_application::ports::NoAssets;
    use mapsloth_domain::{color::Color, geometry::Point};

    use super::*;

    #[test]
    fn terrain_slots_place_uploaded_textures_and_fall_back_to_colours() {
        let texture = ContentHash::parse(&format!("sha256-{}", "a".repeat(64))).unwrap();
        let mut t = Terrain::with_slots(Point::new(4.0, 2.0), 3);
        t.slots[0] = Some(texture.clone());
        t.scales[0] = 2.0;
        t.colors[2] = Some(Color {
            r: 255,
            g: 0,
            b: 0,
            a: 128,
        });
        let mut atlas = atlas::Atlas::default();
        atlas.allocate(texture.clone(), 64, 64).unwrap();
        // The texture's visible part is its left half.
        let parts = HashMap::from([(texture.clone(), [0.0, 0.0, 0.5, 1.0])]);

        let slots = terrain_slots(&t, &NoAssets, &atlas, &parts);
        let s = atlas.get(&texture).unwrap();
        assert_eq!(
            slots.layer,
            [s.layer, -1.0, -1.0],
            "only slot 0 is uploaded"
        );
        let width = s.uv_max[0] - s.uv_min[0];
        assert_eq!(slots.uv[0..2], [s.uv_min[0], s.uv_min[1]]);
        assert_eq!(slots.uv[2], width * 0.5, "the visible half");
        let base = NoAssets.base_size(&texture);
        assert_eq!(
            slots.tile[0..2],
            [(base.x * 0.5 * 2.0) as f32, (base.y * 2.0) as f32],
            "visible size times scale"
        );
        let a = 128.0 / 255.0;
        assert_eq!(slots.color[8..12], [a, 0.0, 0.0, a], "premultiplied");
        assert_eq!(slots.color[0..4], [0.0; 4], "no colour");
        assert_eq!(slots.samples, [t.width as f32, t.height as f32]);
    }
}
