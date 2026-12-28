//! OpenGL 3.3 core / ES 3.0 resources and drawing (ADR-0021).

mod resources;
mod shaders;

use std::ffi::{CStr, c_void};

use glow::HasContext;
use mapsloth_application::ports::{DecodedImage, ViewportFrame};
use mapsloth_domain::{scene::GridKind, terrain::MAX_SLOTS};

use crate::{
    atlas::{self, TILE},
    fills::{FLOATS_PER_PATH_VERTEX, FLOATS_PER_VERTEX},
    instances::FLOATS_PER_OBJECT,
    lights::{FLOATS_PER_LIGHT_VERTEX, preview_darkness},
};
use resources::{
    attribute_buffer, clip_texture, holds, instance_buffer, mask_texture, point_instances,
    texture_array, upload, upload_clips, upload_weights, vertex_buffer, weight_texture,
};
use shaders::{
    CAMERA, FILL_FS, FILL_VS, FLUID_FS, GROUND_FS, GROUND_VS, LIGHT_FS, LIGHT_VS, OBJECT_FS,
    OBJECT_VS, PATH_FS, PATH_VS, SHADE_FS, TERRAIN_FS, UNDERLAY_FS,
};

struct Program {
    id: glow::Program,
    center: Option<glow::UniformLocation>,
    zoom: Option<glow::UniformLocation>,
    viewport: Option<glow::UniformLocation>,
}

/// Where the terrain's slot textures are, for the terrain shader (at most
/// [`MAX_SLOTS`] slots).
#[derive(Debug, Clone, PartialEq)]
pub struct TerrainSlots {
    /// Per slot: UV min x, y and size x, y in the texture array.
    pub uv: Vec<f32>,
    /// Per slot: texture array layer, `-1` = no texture (yet).
    pub layer: Vec<f32>,
    /// Per slot: tile size in grid units.
    pub tile: Vec<f32>,
    /// Per slot: plain colour (premultiplied RGBA; alpha 0 = none), used
    /// where the slot has no texture.
    pub color: Vec<f32>,
    /// Weight samples (width, height) and samples per cell.
    pub samples: [f32; 2],
    /// Samples per grid cell.
    pub samples_per_cell: f32,
}

struct TerrainUniforms {
    count: Option<glow::UniformLocation>,
    weights: Option<glow::UniformLocation>,
    map_size: Option<glow::UniformLocation>,
    samples: Option<glow::UniformLocation>,
    spc: Option<glow::UniformLocation>,
    uv: Option<glow::UniformLocation>,
    layer: Option<glow::UniformLocation>,
    tile: Option<glow::UniformLocation>,
    color: Option<glow::UniformLocation>,
    through: Option<glow::UniformLocation>,
    opacity: Option<glow::UniformLocation>,
}

/// A paint sheet for the next frames (ADR-0056).
#[derive(Debug, Clone, PartialEq)]
pub struct PaintSlots {
    /// Where its slot textures are.
    pub slots: TerrainSlots,
    /// The layer's opacity.
    pub opacity: f32,
    /// How many of the layer's objects are drawn before it.
    pub after: usize,
    /// Its weight map (see [`Gpu::upload_paint_weights`]).
    pub weights: usize,
}

pub struct Gpu {
    gl: glow::Context,
    ground: Program,
    map_size: Option<glow::UniformLocation>,
    grid_kind: Option<glow::UniformLocation>,
    overlay: Option<glow::UniformLocation>,
    backdrop: Option<glow::UniformLocation>,
    fills: Program,
    lights: Program,
    terrain: Program,
    paths: Program,
    path_vao: glow::VertexArray,
    path_vbo: glow::Buffer,
    path_count: i32,
    /// Wall art (ADR-0042), in the path vertex layout.
    wall_vao: glow::VertexArray,
    wall_vbo: glow::Buffer,
    wall_count: i32,
    fluid: Program,
    fluid_uniforms: [Option<glow::UniformLocation>; 5],
    /// The ground's liquids, then each layer's (made as needed).
    fluids: Vec<FluidMap>,
    /// The levels below (see [`UNDERLAY_FS`]); drawn while `underlay_on`.
    underlay: Program,
    underlay_texture: glow::Texture,
    underlay_uniforms: [Option<glow::UniformLocation>; 2],
    underlay_on: bool,
    time: f32,
    terrain_uniforms: TerrainUniforms,
    weights: glow::Texture,
    terrain_slots: Option<TerrainSlots>,
    /// Weight maps of the paint sheets (made as needed).
    paint_weights: Vec<glow::Texture>,
    /// The paint sheets by layer position, in drawing order.
    paints: Vec<Vec<PaintSlots>>,
    shade: Program,
    shade_color: Option<glow::UniformLocation>,
    light_darkness: Option<glow::UniformLocation>,
    light_time: Option<glow::UniformLocation>,
    vision_vao: glow::VertexArray,
    vision_vbo: glow::Buffer,
    vision_count: i32,
    light_vao: glow::VertexArray,
    light_vbo: glow::Buffer,
    light_count: i32,
    /// Fills, paths and objects per layer, in draw order (ADR-0043).
    layers: Vec<LayerBuffers>,
    /// How many of `layers` hold data this frame.
    layer_count: usize,
    /// Layers drawn below the ground's paths and liquids and the grid.
    ground_layers: usize,
    /// The layer wall art is drawn below.
    walls_before: usize,
    /// Door and portal images, drawn with the wall art (ADR-0066); made on
    /// first use.
    art: Option<LayerBuffers>,
    objects: Program,
    outline: Option<glow::UniformLocation>,
    empty_vao: glow::VertexArray,
    /// The editor's marks on top of everything (wall lines, doors, lights).
    marks_vao: glow::VertexArray,
    marks_vbo: glow::Buffer,
    marks_count: i32,
    selection_vao: glow::VertexArray,
    selection_vbo: glow::Buffer,
    selection_count: i32,
    pages: glow::Texture,
    pages_uniform: Option<glow::UniformLocation>,
    masks: glow::Texture,
    masks_uniform: Option<glow::UniformLocation>,
    /// Clip polygons of the layers' objects, of the selection (ADR-0047)
    /// and of the door and portal images (a broken door's pieces, ADR-0070).
    clips_uniform: Option<glow::UniformLocation>,
    scene_clips: glow::Texture,
    selection_clips: glow::Texture,
    art_clips: glow::Texture,
    mips_dirty: bool,
}

/// Why setting up the GPU failed (mapped to the port's `ViewportError`).
#[derive(Debug)]
pub enum GpuError {
    /// A shader did not compile or link.
    Shader(String),
    /// Creating a buffer, texture or program failed.
    Resources(String),
}

impl From<String> for GpuError {
    /// glow reports resource creation failures as strings.
    fn from(e: String) -> Self {
        Self::Resources(e)
    }
}

unsafe fn compile(
    gl: &glow::Context,
    header: &str,
    vs: &str,
    fs: &str,
) -> Result<Program, GpuError> {
    // SAFETY: the GL context is current (this function's contract); uses only the objects
    // created here, sources are Rust strings.
    unsafe {
        let program = gl.create_program()?;
        for (kind, src) in [
            (glow::VERTEX_SHADER, format!("{CAMERA}{vs}")),
            (glow::FRAGMENT_SHADER, fs.to_string()),
        ] {
            let shader = gl.create_shader(kind)?;
            gl.shader_source(shader, &format!("{header}{src}"));
            gl.compile_shader(shader);
            if !gl.get_shader_compile_status(shader) {
                return Err(GpuError::Shader(gl.get_shader_info_log(shader)));
            }
            gl.attach_shader(program, shader);
            gl.delete_shader(shader);
        }
        gl.link_program(program);
        if !gl.get_program_link_status(program) {
            return Err(GpuError::Shader(gl.get_program_info_log(program)));
        }
        Ok(Program {
            center: gl.get_uniform_location(program, "u_center"),
            zoom: gl.get_uniform_location(program, "u_zoom"),
            viewport: gl.get_uniform_location(program, "u_viewport"),
            id: program,
        })
    }
}

/// One layer's data to upload: fill and path vertices, object instances.
#[derive(Debug, Clone, Default)]
pub struct LayerData {
    pub fills: Vec<f32>,
    pub paths: Vec<f32>,
    pub objects: Vec<f32>,
}

/// The liquids of the ground or a layer: the mask's texture and its size
/// (`None`: no liquids there).
struct FluidMap {
    mask: glow::Texture,
    size: Option<(u32, u32)>,
}

/// One layer's fill and path vertices and object instances.
struct LayerBuffers {
    fill_vao: glow::VertexArray,
    fill_vbo: glow::Buffer,
    fill_count: i32,
    path_vao: glow::VertexArray,
    path_vbo: glow::Buffer,
    path_count: i32,
    object_vao: glow::VertexArray,
    object_vbo: glow::Buffer,
    object_count: i32,
}

/// Empty buffers for a layer.
///
/// # Safety
/// The GL context must be current.
unsafe fn layer_buffers(gl: &glow::Context) -> Result<LayerBuffers, String> {
    // SAFETY: the context is current (this function's contract).
    let (fill_vao, fill_vbo) = unsafe { vertex_buffer(gl)? };
    // SAFETY: the context is current (this function's contract).
    let (path_vao, path_vbo) =
        unsafe { attribute_buffer(gl, FLOATS_PER_PATH_VERTEX, &PATH_ATTRIBUTES)? };
    // SAFETY: the context is current (this function's contract).
    let (object_vao, object_vbo) = unsafe { instance_buffer(gl)? };
    Ok(LayerBuffers {
        fill_vao,
        fill_vbo,
        fill_count: 0,
        path_vao,
        path_vbo,
        path_count: 0,
        object_vao,
        object_vbo,
        object_count: 0,
    })
}

/// The path vertex attributes: location, floats, byte offset.
const PATH_ATTRIBUTES: [(u32, i32, i32); 7] = [
    (0, 2, 0),
    (1, 2, 8),
    (2, 2, 16),
    (3, 2, 24),
    (4, 1, 32),
    (5, 1, 36),
    (6, 1, 40),
];

/// Pads `image` to full slots and splits off its colorable mask: pure-red
/// pixels (green = blue = 0, red > 0; the Dungeondraft convention) become
/// gray with their red value as shading and get mask 255.
/// Returns (RGBA, mask).
pub fn split_masks(image: &DecodedImage) -> (Vec<u8>, Vec<u8>) {
    let (w, h) = (image.width as usize, image.height as usize);
    let (across, down) = atlas::block(image.width, image.height);
    let (row, rows) = ((across * TILE) as usize, (down * TILE) as usize);
    let mut rgba = vec![0u8; row * rows * 4];
    let mut mask = vec![0u8; row * rows];
    for y in 0..h {
        for x in 0..w {
            let src = (y * w + x) * 4;
            let px = &image.rgba[src..src + 4];
            let dst = y * row + x;
            if px[0] > 0 && px[1] == 0 && px[2] == 0 {
                rgba[dst * 4..dst * 4 + 4].copy_from_slice(&[px[0], px[0], px[0], px[3]]);
                mask[dst] = 255;
            } else {
                rgba[dst * 4..dst * 4 + 4].copy_from_slice(px);
            }
        }
    }
    (rgba, mask)
}

impl Gpu {
    /// # Safety
    /// The GL context must be current.
    pub unsafe fn new(get_proc_address: &dyn Fn(&CStr) -> *const c_void) -> Result<Self, GpuError> {
        // SAFETY: the caller made the context current (this function's contract) and
        // `get_proc_address` resolves its functions.
        unsafe {
            let gl = glow::Context::from_loader_function_cstr(|name| get_proc_address(name));
            let header = if gl.version().is_embedded {
                "#version 300 es\nprecision highp float;\n"
            } else {
                "#version 330 core\n"
            };
            let ground = compile(&gl, header, GROUND_VS, GROUND_FS)?;
            let map_size = gl.get_uniform_location(ground.id, "u_map_size");
            let grid_kind = gl.get_uniform_location(ground.id, "u_grid");
            let overlay = gl.get_uniform_location(ground.id, "u_overlay");
            let backdrop = gl.get_uniform_location(ground.id, "u_backdrop");
            let objects = compile(&gl, header, OBJECT_VS, OBJECT_FS)?;
            let fills = compile(&gl, header, FILL_VS, FILL_FS)?;
            let lights = compile(&gl, header, LIGHT_VS, LIGHT_FS)?;
            let light_darkness = gl.get_uniform_location(lights.id, "u_darkness");
            let light_time = gl.get_uniform_location(lights.id, "u_time");
            let terrain = compile(&gl, header, GROUND_VS, TERRAIN_FS)?;
            let paths = compile(&gl, header, PATH_VS, PATH_FS)?;
            let (path_vao, path_vbo) =
                attribute_buffer(&gl, FLOATS_PER_PATH_VERTEX, &PATH_ATTRIBUTES)?;
            let (wall_vao, wall_vbo) =
                attribute_buffer(&gl, FLOATS_PER_PATH_VERTEX, &PATH_ATTRIBUTES)?;
            let fluid = compile(&gl, header, GROUND_VS, FLUID_FS)?;
            let fluid_uniforms = [
                "u_fluids",
                "u_fluid_size",
                "u_map_size",
                "u_time",
                "u_opacity",
            ]
            .map(|n| gl.get_uniform_location(fluid.id, n));
            let underlay = compile(&gl, header, GROUND_VS, UNDERLAY_FS)?;
            let underlay_uniforms =
                ["u_underlay", "u_map_size"].map(|n| gl.get_uniform_location(underlay.id, n));
            let underlay_texture = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(underlay_texture));
            for (name, value) in [
                (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, name, value as i32);
            }
            gl.bind_texture(glow::TEXTURE_2D, None);
            let at = |name: &str| gl.get_uniform_location(terrain.id, name);
            let terrain_uniforms = TerrainUniforms {
                weights: at("u_weights"),
                count: at("u_slot_count"),
                map_size: at("u_map_size"),
                samples: at("u_samples"),
                spc: at("u_spc"),
                uv: at("u_slot_uv"),
                layer: at("u_slot_layer"),
                tile: at("u_slot_tile"),
                color: at("u_slot_color"),
                through: at("u_through"),
                opacity: at("u_opacity"),
            };
            // Asset images are always on unit 0, their masks on unit 1.
            for program in [&paths, &fills, &terrain] {
                gl.use_program(Some(program.id));
                for (name, unit) in [("u_pages", 0), ("u_masks", 1)] {
                    let sampler = gl.get_uniform_location(program.id, name);
                    gl.uniform_1_i32(sampler.as_ref(), unit);
                }
            }
            gl.use_program(None);
            let weights = weight_texture(&gl)?;
            let shade = compile(&gl, header, GROUND_VS, SHADE_FS)?;
            let shade_color = gl.get_uniform_location(shade.id, "u_shade");
            let (vision_vao, vision_vbo) = attribute_buffer(
                &gl,
                FLOATS_PER_LIGHT_VERTEX,
                &[(0, 2, 0), (1, 2, 8), (2, 2, 16), (3, 4, 24)],
            )?;
            let (light_vao, light_vbo) = attribute_buffer(
                &gl,
                FLOATS_PER_LIGHT_VERTEX,
                &[(0, 2, 0), (1, 2, 8), (2, 2, 16), (3, 4, 24), (4, 4, 40)],
            )?;

            let outline = gl.get_uniform_location(objects.id, "u_outline");
            let empty_vao = gl.create_vertex_array()?;
            let (marks_vao, marks_vbo) = instance_buffer(&gl)?;
            let (selection_vao, selection_vbo) = instance_buffer(&gl)?;
            let pages_uniform = gl.get_uniform_location(objects.id, "u_pages");
            let masks_uniform = gl.get_uniform_location(objects.id, "u_masks");
            let clips_uniform = gl.get_uniform_location(objects.id, "u_clips");
            let scene_clips = clip_texture(&gl)?;
            let selection_clips = clip_texture(&gl)?;
            let art_clips = clip_texture(&gl)?;

            // Asset images (RGBA) and their colorable masks (R8).
            let pages = texture_array(&gl, glow::RGBA8)?;
            let masks = texture_array(&gl, glow::R8)?;
            Ok(Self {
                gl,
                ground,
                map_size,
                grid_kind,
                overlay,
                backdrop,
                fills,
                lights,
                terrain,
                paths,
                path_vao,
                path_vbo,
                path_count: 0,
                wall_vao,
                wall_vbo,
                wall_count: 0,
                fluid,
                fluid_uniforms,
                fluids: Vec::new(),
                underlay,
                underlay_texture,
                underlay_uniforms,
                underlay_on: false,
                time: 0.0,
                terrain_uniforms,
                weights,
                terrain_slots: None,
                paint_weights: Vec::new(),
                paints: Vec::new(),
                shade,
                shade_color,
                light_darkness,
                light_time,
                vision_vao,
                vision_vbo,
                vision_count: 0,
                light_vao,
                light_vbo,
                light_count: 0,
                layers: Vec::new(),
                layer_count: 0,
                ground_layers: 0,
                walls_before: 0,
                art: None,
                objects,
                outline,
                empty_vao,
                marks_vao,
                marks_vbo,
                marks_count: 0,
                selection_vao,
                selection_vbo,
                selection_count: 0,
                pages,
                pages_uniform,
                masks,
                masks_uniform,
                clips_uniform,
                scene_clips,
                selection_clips,
                art_clips,
                mips_dirty: false,
            })
        }
    }

    /// Each layer's fill and path vertices and object instances, bottom first, and
    /// where the ground ends and wall art goes (`layers::draw_plan`).
    ///
    /// # Safety
    /// The GL context must be current.
    pub unsafe fn upload_layers(
        &mut self,
        layers: &[LayerData],
        clips: &[f32],
        ground: usize,
        walls_before: usize,
    ) -> Result<(), String> {
        // SAFETY: the context is current (caller's contract).
        unsafe { upload_clips(&self.gl, self.scene_clips, clips) };
        while self.layers.len() < layers.len() {
            // SAFETY: the context is current (caller's contract).
            self.layers.push(unsafe { layer_buffers(&self.gl)? });
        }
        for (buffers, data) in self.layers.iter_mut().zip(layers) {
            // SAFETY: the GL context is current (this function's contract); `upload` copies
            // exactly the slices given.
            unsafe {
                upload(&self.gl, buffers.fill_vbo, &data.fills);
                upload(&self.gl, buffers.path_vbo, &data.paths);
                upload(&self.gl, buffers.object_vbo, &data.objects);
            }
            buffers.fill_count = (data.fills.len() / FLOATS_PER_VERTEX) as i32;
            buffers.path_count = (data.paths.len() / FLOATS_PER_PATH_VERTEX) as i32;
            buffers.object_count = (data.objects.len() / FLOATS_PER_OBJECT) as i32;
        }
        self.layer_count = layers.len();
        self.ground_layers = ground.min(layers.len());
        self.walls_before = walls_before.min(layers.len());
        Ok(())
    }

    /// The editor's marks, drawn on top (object instance layout).
    ///
    /// # Safety
    /// The GL context must be current.
    pub unsafe fn upload_marks(&mut self, data: &[f32]) {
        // SAFETY: the GL context is current (this function's contract); `upload` copies
        // exactly `data`.
        unsafe { upload(&self.gl, self.marks_vbo, data) };
        self.marks_count = (data.len() / FLOATS_PER_OBJECT) as i32;
    }

    /// Draws layers `range`: each its fills, then its objects; wall art
    /// just before layer `walls_before`.
    fn draw_layers(&self, frame: &ViewportFrame, range: std::ops::Range<usize>) {
        let gl = &self.gl;
        // SAFETY: only called from `draw`, with the context current.
        unsafe {
            for i in range {
                if i == self.walls_before {
                    self.draw_walls(frame);
                }
                let b = &self.layers[i];
                if b.fill_count > 0 {
                    self.set_camera(&self.fills, frame);
                    gl.bind_vertex_array(Some(b.fill_vao));
                    gl.draw_arrays(glow::TRIANGLES, 0, b.fill_count);
                }
                self.draw_strips(frame, b.path_vao, b.path_count);
                let opacity = frame.scene.layers.get(i).map_or(1.0, |l| l.opacity);
                self.draw_fluids(frame, i + 1, opacity as f32);
                // Objects with the paint sheets between them (ADR-0056).
                let mut drawn = 0;
                for paint in self.paints.get(i).into_iter().flatten() {
                    self.draw_objects(frame, b, drawn, paint.after);
                    drawn = drawn.max(paint.after);
                    if let Some(&weights) = self.paint_weights.get(paint.weights) {
                        self.draw_splat(frame, weights, &paint.slots, 0.0, paint.opacity);
                    }
                }
                self.draw_objects(frame, b, drawn, usize::MAX);
            }
        }
    }

    /// `count` vertices of `vao` in the path layout (paths, wall art).
    fn draw_strips(&self, frame: &ViewportFrame, vao: glow::VertexArray, count: i32) {
        if count == 0 {
            return;
        }
        let gl = &self.gl;
        // SAFETY: only called from `draw`, with the context current.
        unsafe {
            self.set_camera(&self.paths, frame);
            gl.bind_vertex_array(Some(vao));
            gl.draw_arrays(glow::TRIANGLES, 0, count);
        }
    }

    /// The liquids of `fluids[index]` (0: the ground's), if any.
    fn draw_fluids(&self, frame: &ViewportFrame, index: usize, opacity: f32) {
        let Some((map, (width, height))) = self.fluids.get(index).and_then(|f| Some((f, f.size?)))
        else {
            return;
        };
        let gl = &self.gl;
        let size = frame.scene.size;
        let [mask, mask_size, map_size, time, alpha] = &self.fluid_uniforms;
        // SAFETY: only called from `draw`, with the context current.
        unsafe {
            self.set_camera(&self.fluid, frame);
            gl.active_texture(glow::TEXTURE2);
            gl.bind_texture(glow::TEXTURE_2D, Some(map.mask));
            gl.active_texture(glow::TEXTURE0);
            gl.uniform_1_i32(mask.as_ref(), 2);
            gl.uniform_2_f32(mask_size.as_ref(), width as f32, height as f32);
            gl.uniform_2_f32(map_size.as_ref(), size.x as f32, size.y as f32);
            gl.uniform_1_f32(time.as_ref(), self.time);
            gl.uniform_1_f32(alpha.as_ref(), opacity);
            gl.bind_vertex_array(Some(self.empty_vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 6);
            gl.active_texture(glow::TEXTURE2);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.active_texture(glow::TEXTURE0);
        }
    }

    /// Wall art (ADR-0042), then door and portal images (ADR-0066).
    fn draw_walls(&self, frame: &ViewportFrame) {
        self.draw_strips(frame, self.wall_vao, self.wall_count);
        if let Some(art) = &self.art {
            let gl = &self.gl;
            // SAFETY: only called from `draw`, with the context current.
            unsafe {
                gl.active_texture(glow::TEXTURE3);
                gl.bind_texture(glow::TEXTURE_2D, Some(self.art_clips));
                gl.active_texture(glow::TEXTURE0);
            }
            self.draw_objects(frame, art, 0, usize::MAX);
            // SAFETY: as above; the layers drawn after use theirs.
            unsafe {
                gl.active_texture(glow::TEXTURE3);
                gl.bind_texture(glow::TEXTURE_2D, Some(self.scene_clips));
                gl.active_texture(glow::TEXTURE0);
            }
        }
    }

    /// Replaces the door and portal images (object instance layout) and
    /// their clip polygons.
    ///
    /// # Safety
    /// The GL context must be current.
    pub unsafe fn upload_art(&mut self, data: &[f32], clips: &[f32]) -> Result<(), String> {
        // SAFETY: the context is current (caller's contract).
        unsafe { upload_clips(&self.gl, self.art_clips, clips) };
        if self.art.is_none() {
            // SAFETY: the context is current (caller's contract).
            self.art = Some(unsafe { layer_buffers(&self.gl)? });
        }
        if let Some(art) = &mut self.art {
            // SAFETY: the GL context is current (this function's contract); `upload` copies
            // exactly `data`.
            unsafe { upload(&self.gl, art.object_vbo, data) };
            art.object_count = (data.len() / FLOATS_PER_OBJECT) as i32;
        }
        Ok(())
    }

    /// Replaces the terrain weight map: `weights` has `slots` bytes per
    /// sample; it is stored four slots per RGBA layer.
    ///
    /// # Safety
    /// The GL context must be current.
    pub unsafe fn upload_terrain_weights(
        &mut self,
        width: u32,
        height: u32,
        slots: usize,
        weights: &[u8],
    ) {
        // SAFETY: the GL context is current (this function's contract).
        unsafe { upload_weights(&self.gl, self.weights, width, height, slots, weights) };
    }

    /// Replaces paint weight map number `layer` (like
    /// [`Gpu::upload_terrain_weights`]).
    ///
    /// # Safety
    /// The GL context must be current.
    pub unsafe fn upload_paint_weights(
        &mut self,
        layer: usize,
        width: u32,
        height: u32,
        slots: usize,
        weights: &[u8],
    ) {
        while self.paint_weights.len() <= layer {
            // SAFETY: the GL context is current (this function's contract).
            match unsafe { weight_texture(&self.gl) } {
                Ok(t) => self.paint_weights.push(t),
                Err(e) => {
                    eprintln!("mapsloth: paint weights: {e}");
                    return;
                }
            }
        }
        let texture = self.paint_weights[layer];
        // SAFETY: the GL context is current (this function's contract).
        unsafe { upload_weights(&self.gl, texture, width, height, slots, weights) };
    }

    /// The paint sheets for the next frames, by layer position.
    pub fn set_paints(&mut self, paints: Vec<Vec<PaintSlots>>) {
        self.paints = paints;
    }

    /// Draws objects `from..to` of layer buffers `b` (instances in order).
    fn draw_objects(&self, frame: &ViewportFrame, b: &LayerBuffers, from: usize, to: usize) {
        let to = to.min(b.object_count.max(0) as usize);
        if from >= to {
            return;
        }
        let gl = &self.gl;
        // SAFETY: only called from `draw`, with the context current; `from..to` lies within
        // the instances uploaded to `b.object_vbo`, so the attributes stay inside the buffer.
        unsafe {
            self.set_camera(&self.objects, frame);
            gl.uniform_1_f32(self.outline.as_ref(), 0.0);
            gl.bind_vertex_array(Some(b.object_vao));
            // No base instance in GL 3.3 / ES 3.0: point the attributes at `from`.
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(b.object_vbo));
            point_instances(gl, from);
            gl.draw_arrays_instanced(glow::TRIANGLES, 0, 6, (to - from) as i32);
            if from > 0 {
                point_instances(gl, 0);
            }
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
        }
    }

    /// Draws a splat map: the ground's terrain (`through` 1: the base slot
    /// shows through see-through textures) or a layer's paint (0).
    fn draw_splat(
        &self,
        frame: &ViewportFrame,
        weights: glow::Texture,
        t: &TerrainSlots,
        through: f32,
        opacity: f32,
    ) {
        let gl = &self.gl;
        let size = frame.scene.size;
        // SAFETY: only called from `draw`, with the context current; the weight texture and
        // the slot arrays (at most `MAX_SLOTS` entries) are this `Gpu`'s.
        unsafe {
            let u = &self.terrain_uniforms;
            self.set_camera(&self.terrain, frame);
            gl.active_texture(glow::TEXTURE2);
            gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(weights));
            gl.active_texture(glow::TEXTURE0);
            gl.uniform_1_i32(u.weights.as_ref(), 2);
            gl.uniform_2_f32(u.map_size.as_ref(), size.x as f32, size.y as f32);
            gl.uniform_2_f32(u.samples.as_ref(), t.samples[0], t.samples[1]);
            gl.uniform_1_f32(u.spc.as_ref(), t.samples_per_cell);
            gl.uniform_1_i32(u.count.as_ref(), t.layer.len().min(MAX_SLOTS) as i32);
            gl.uniform_4_f32_slice(u.uv.as_ref(), &t.uv);
            gl.uniform_1_f32_slice(u.layer.as_ref(), &t.layer);
            gl.uniform_2_f32_slice(u.tile.as_ref(), &t.tile);
            gl.uniform_4_f32_slice(u.color.as_ref(), &t.color);
            gl.uniform_1_f32(u.through.as_ref(), through);
            gl.uniform_1_f32(u.opacity.as_ref(), opacity);
            gl.bind_vertex_array(Some(self.empty_vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 6);
            gl.active_texture(glow::TEXTURE2);
            gl.bind_texture(glow::TEXTURE_2D_ARRAY, None);
            gl.active_texture(glow::TEXTURE0);
        }
    }

    /// # Safety
    /// The GL context must be current.
    pub unsafe fn upload_paths(&mut self, data: &[f32]) {
        // SAFETY: the GL context is current (this function's contract); `upload` copies
        // exactly `data`.
        unsafe { upload(&self.gl, self.path_vbo, data) };
        self.path_count = (data.len() / FLOATS_PER_PATH_VERTEX) as i32;
    }

    /// Wall art in the path vertex layout (ADR-0042).
    ///
    /// # Safety
    /// The GL context must be current.
    pub unsafe fn upload_walls(&mut self, data: &[f32]) {
        // SAFETY: the GL context is current (this function's contract); `upload` copies
        // exactly `data`.
        unsafe { upload(&self.gl, self.wall_vbo, data) };
        self.wall_count = (data.len() / FLOATS_PER_PATH_VERTEX) as i32;
    }

    /// Replaces the liquid masks (size and RGBA: water, lava, swamp, acid):
    /// the ground's, then each layer's; `None` = no liquids there.
    ///
    /// # Safety
    /// The GL context must be current.
    pub unsafe fn upload_fluids(
        &mut self,
        masks: &[Option<(u32, u32, Vec<u8>)>],
    ) -> Result<(), String> {
        let gl = &self.gl;
        for f in &mut self.fluids {
            f.size = None;
        }
        // Textures only up to the last one in use.
        let used = masks.iter().rposition(Option::is_some).map_or(0, |i| i + 1);
        while self.fluids.len() < used {
            // SAFETY: the context is current (this function's contract).
            let mask = unsafe { mask_texture(gl)? };
            self.fluids.push(FluidMap { mask, size: None });
        }
        for (map, mask) in self.fluids.iter_mut().zip(masks) {
            let Some((width, height, rgba)) = mask else {
                continue;
            };
            if !holds(rgba, *width, *height, 1, 4) {
                debug_assert!(false, "liquid mask doesn't match {width} × {height}");
                continue;
            }
            // SAFETY: the GL context is current (this function's contract); `rgba` was checked to
            // hold the `width × height` RGBA texels GL reads.
            unsafe {
                gl.bind_texture(glow::TEXTURE_2D, Some(map.mask));
                gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
                gl.tex_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    glow::RGBA8 as i32,
                    *width as i32,
                    *height as i32,
                    0,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    glow::PixelUnpackData::Slice(Some(rgba)),
                );
                gl.bind_texture(glow::TEXTURE_2D, None);
            }
            map.size = Some((*width, *height));
        }
        Ok(())
    }

    /// Replaces the image of the levels below (RGBA, straight alpha, over
    /// the map area).
    ///
    /// # Safety
    /// The GL context must be current.
    pub unsafe fn upload_underlay(&mut self, image: &DecodedImage) {
        if !holds(&image.rgba, image.width, image.height, 1, 4) {
            debug_assert!(false, "underlay image is shorter than its size");
            return;
        }
        let gl = &self.gl;
        // SAFETY: the GL context is current (this function's contract); `image.rgba` was
        // checked to hold the `width × height` RGBA texels GL reads.
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(self.underlay_texture));
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                image.width as i32,
                image.height as i32,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(&image.rgba)),
            );
            gl.bind_texture(glow::TEXTURE_2D, None);
        }
    }

    /// Whether to draw the uploaded image of the levels below.
    pub fn show_underlay(&mut self, on: bool) {
        self.underlay_on = on;
    }

    /// Animation time in seconds for the liquid surface.
    pub fn set_time(&mut self, seconds: f32) {
        self.time = seconds;
    }

    /// Terrain slot placement for the next frames; `None` = no terrain.
    pub fn set_terrain(&mut self, slots: Option<TerrainSlots>) {
        self.terrain_slots = slots;
    }

    /// The vision preview's visible area (light vertex layout); empty = off.
    ///
    /// # Safety
    /// The GL context must be current.
    pub unsafe fn upload_vision(&mut self, data: &[f32]) {
        // SAFETY: the GL context is current (this function's contract); `upload` copies
        // exactly `data`.
        unsafe { upload(&self.gl, self.vision_vbo, data) };
        self.vision_count = (data.len() / FLOATS_PER_LIGHT_VERTEX) as i32;
    }

    /// # Safety
    /// The GL context must be current.
    pub unsafe fn upload_lights(&mut self, data: &[f32]) {
        // SAFETY: the GL context is current (this function's contract); `upload` copies
        // exactly `data`.
        unsafe { upload(&self.gl, self.light_vbo, data) };
        self.light_count = (data.len() / FLOATS_PER_LIGHT_VERTEX) as i32;
    }

    /// # Safety
    /// The GL context must be current.
    pub unsafe fn upload_selection(&mut self, data: &[f32], clips: &[f32]) {
        // SAFETY: the GL context is current (this function's contract); `upload` and
        // `upload_clips` copy exactly the slices given.
        unsafe {
            upload(&self.gl, self.selection_vbo, data);
            upload_clips(&self.gl, self.selection_clips, clips);
        }
        self.selection_count = (data.len() / FLOATS_PER_OBJECT) as i32;
    }

    /// Uploads `image` into the slots from `slot` on, padded with
    /// transparency so no pixels of a previous occupant remain.
    ///
    /// # Safety
    /// The GL context must be current.
    pub unsafe fn upload_tile(&mut self, slot: u32, image: &DecodedImage) {
        let (x, y, layer) = atlas::origin(slot);
        let (rgba, mask) = split_masks(image);
        let (across, down) = atlas::block(image.width, image.height);
        let gl = &self.gl;
        // SAFETY: the GL context is current (this function's contract); `split_masks` pads
        // both images to the slots GL reads.
        unsafe {
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            for (texture, format, data) in [
                (self.pages, glow::RGBA, &rgba),
                (self.masks, glow::RED, &mask),
            ] {
                gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(texture));
                gl.tex_sub_image_3d(
                    glow::TEXTURE_2D_ARRAY,
                    0,
                    x as i32,
                    y as i32,
                    layer as i32,
                    (across * TILE) as i32,
                    (down * TILE) as i32,
                    1,
                    format,
                    glow::UNSIGNED_BYTE,
                    glow::PixelUnpackData::Slice(Some(data)),
                );
            }
            gl.bind_texture(glow::TEXTURE_2D_ARRAY, None);
        }
        self.mips_dirty = true;
    }

    fn set_camera(&self, p: &Program, frame: &ViewportFrame) {
        let gl = &self.gl;
        // SAFETY: only called from `draw`, with the context current.
        unsafe {
            gl.use_program(Some(p.id));
            let c = frame.camera.center;
            gl.uniform_2_f32(p.center.as_ref(), c.x as f32, c.y as f32);
            gl.uniform_1_f32(p.zoom.as_ref(), frame.camera.zoom as f32);
            gl.uniform_2_f32(
                p.viewport.as_ref(),
                frame.size.x as f32,
                frame.size.y as f32,
            );
        }
    }

    /// The ground: the map's base colour, the grid, the backdrop around it.
    fn draw_ground(&self, frame: &ViewportFrame) {
        let gl = &self.gl;
        // SAFETY: only called from `draw`, whose contract has the GL context current; draws
        // only from this `Gpu`'s own buffers and textures.
        unsafe {
            self.set_camera(&self.ground, frame);
            let size = frame.scene.size;
            gl.uniform_2_f32(self.map_size.as_ref(), size.x as f32, size.y as f32);
            let grid = match frame.scene.grid.kind {
                GridKind::None => 0.0,
                GridKind::Square => 1.0,
                GridKind::HexRow => 2.0,
                GridKind::HexColumn => 3.0,
            };
            gl.uniform_1_f32(self.grid_kind.as_ref(), grid);
            gl.uniform_1_f32(self.overlay.as_ref(), 0.0);
            let b = frame.backdrop;
            let channel = |v: u8| f32::from(v) / 255.0;
            gl.uniform_3_f32(
                self.backdrop.as_ref(),
                channel(b.r),
                channel(b.g),
                channel(b.b),
            );
            gl.bind_vertex_array(Some(self.empty_vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 6);
        }
    }

    /// The levels below, baked into one image (ADR-0046).
    fn draw_underlay(&self, frame: &ViewportFrame) {
        let gl = &self.gl;
        // SAFETY: only called from `draw`, whose contract has the GL context current; draws
        // only from this `Gpu`'s own buffers and textures.
        unsafe {
            let [texture, map_size] = &self.underlay_uniforms;
            self.set_camera(&self.underlay, frame);
            gl.active_texture(glow::TEXTURE2);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.underlay_texture));
            gl.active_texture(glow::TEXTURE0);
            gl.uniform_1_i32(texture.as_ref(), 2);
            gl.uniform_2_f32(
                map_size.as_ref(),
                frame.scene.size.x as f32,
                frame.scene.size.y as f32,
            );
            gl.bind_vertex_array(Some(self.empty_vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 6);
            gl.active_texture(glow::TEXTURE2);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.active_texture(glow::TEXTURE0);
        }
    }

    /// Binds the asset pages, colour masks and clip polygons for the object
    /// shader.
    fn bind_object_textures(&self, frame: &ViewportFrame) {
        let gl = &self.gl;
        // SAFETY: only called from `draw`, whose contract has the GL context current; draws
        // only from this `Gpu`'s own buffers and textures.
        unsafe {
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(self.masks));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(self.pages));
            gl.active_texture(glow::TEXTURE3);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.scene_clips));
            gl.active_texture(glow::TEXTURE0);
            self.set_camera(&self.objects, frame);
            gl.uniform_1_i32(self.masks_uniform.as_ref(), 1);
            gl.uniform_1_i32(self.pages_uniform.as_ref(), 0);
            gl.uniform_1_i32(self.clips_uniform.as_ref(), 3);
        }
    }

    /// The marks on objects, then the selection's outlines.
    fn draw_marks(&self, frame: &ViewportFrame) {
        let gl = &self.gl;
        // SAFETY: only called from `draw`, whose contract has the GL context current; draws
        // only from this `Gpu`'s own buffers and textures.
        unsafe {
            self.set_camera(&self.objects, frame);
            for (vao, count, outline) in [
                (self.marks_vao, self.marks_count, 0.0),
                (self.selection_vao, self.selection_count, 1.0),
            ] {
                if count > 0 && outline > 0.5 {
                    gl.active_texture(glow::TEXTURE3);
                    gl.bind_texture(glow::TEXTURE_2D, Some(self.selection_clips));
                    gl.active_texture(glow::TEXTURE0);
                }
                if count > 0 {
                    gl.uniform_1_f32(self.outline.as_ref(), outline);
                    gl.bind_vertex_array(Some(vao));
                    gl.draw_arrays_instanced(glow::TRIANGLES, 0, 6, count);
                }
            }
        }
    }

    /// Darkens the map like the VTT will, then lets the lights restore it
    /// (multiplied onto what is below).
    fn draw_lights(&self, frame: &ViewportFrame) {
        let gl = &self.gl;
        // SAFETY: only called from `draw`, whose contract has the GL context current; draws
        // only from this `Gpu`'s own buffers and textures.
        unsafe {
            let darkness = preview_darkness(frame.scene.darkness);
            self.set_camera(&self.shade, frame);
            gl.uniform_4_f32(self.shade_color.as_ref(), 0.0, 0.0, 0.0, darkness);
            gl.bind_vertex_array(Some(self.empty_vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 6);
            self.set_camera(&self.lights, frame);
            gl.uniform_1_f32(self.light_darkness.as_ref(), darkness);
            gl.uniform_1_f32(self.light_time.as_ref(), self.time);
            gl.blend_func(glow::DST_COLOR, glow::ONE);
            gl.bind_vertex_array(Some(self.light_vao));
            gl.draw_arrays(glow::TRIANGLES, 0, self.light_count);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
        }
    }

    /// Marks what is visible in the stencil buffer, then darkens the rest.
    fn draw_vision(&self, frame: &ViewportFrame) {
        let gl = &self.gl;
        // SAFETY: only called from `draw`, whose contract has the GL context current; draws
        // only from this `Gpu`'s own buffers and textures.
        unsafe {
            gl.enable(glow::STENCIL_TEST);
            gl.stencil_mask(0xff);
            gl.clear_stencil(0);
            gl.clear(glow::STENCIL_BUFFER_BIT);
            gl.stencil_func(glow::ALWAYS, 1, 0xff);
            gl.stencil_op(glow::KEEP, glow::KEEP, glow::REPLACE);
            gl.color_mask(false, false, false, false);
            self.set_camera(&self.lights, frame);
            gl.bind_vertex_array(Some(self.vision_vao));
            gl.draw_arrays(glow::TRIANGLES, 0, self.vision_count);
            gl.color_mask(true, true, true, true);
            gl.stencil_func(glow::NOTEQUAL, 1, 0xff);
            gl.stencil_op(glow::KEEP, glow::KEEP, glow::KEEP);
            self.set_camera(&self.shade, frame);
            gl.uniform_4_f32(self.shade_color.as_ref(), 0.0, 0.0, 0.0, 0.62);
            gl.bind_vertex_array(Some(self.empty_vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 6);
            gl.disable(glow::STENCIL_TEST);
            // The UI on top (FemtoVG) fills and strokes paths through
            // the stencil buffer and expects it cleared: marks left
            // here filled the wall draft. Clear our rectangle (the
            // scissor is still on) and reset what was changed.
            gl.stencil_func(glow::ALWAYS, 0, 0xff);
            gl.stencil_op(glow::KEEP, glow::KEEP, glow::KEEP);
            gl.stencil_mask(0xff);
            gl.clear_stencil(0);
            gl.clear(glow::STENCIL_BUFFER_BIT);
        }
    }

    /// Draws into `frame.rect_px` and restores the GL state the UI relies on.
    ///
    /// # Safety
    /// The GL context must be current.
    pub unsafe fn draw(&mut self, frame: &ViewportFrame) {
        let gl = &self.gl;
        let [x, y, w, h] = frame.rect_px;
        // SAFETY: the GL context is current (this function's contract); draws only from
        // buffers and textures this `Gpu` created, with vertex counts taken from the uploaded
        // data's lengths.
        unsafe {
            gl.viewport(x, y, w, h);
            gl.enable(glow::SCISSOR_TEST);
            gl.scissor(x, y, w, h);
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::STENCIL_TEST);

            gl.disable(glow::BLEND);
            self.draw_ground(frame);

            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            // The levels below, under everything of the current level.
            if self.underlay_on {
                self.draw_underlay(frame);
            }
            if self.mips_dirty {
                for texture in [self.pages, self.masks] {
                    gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(texture));
                    gl.generate_mipmap(glow::TEXTURE_2D_ARRAY);
                }
                self.mips_dirty = false;
            }
            // Terrain, floor fills, then the grid above them, then objects.
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(self.masks));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(self.pages));
            if let Some(t) = &self.terrain_slots {
                self.draw_splat(frame, self.weights, t, 1.0, 1.0);
            }
            // The objects' textures stay bound for every layer.
            self.bind_object_textures(frame);
            // Floor layers, then paths, liquids and the grid (ADR-0043).
            self.draw_layers(frame, 0..self.ground_layers);
            self.draw_strips(frame, self.path_vao, self.path_count);
            self.draw_fluids(frame, 0, 1.0);
            self.set_camera(&self.ground, frame);
            gl.uniform_1_f32(self.overlay.as_ref(), 1.0);
            gl.bind_vertex_array(Some(self.empty_vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 6);

            // The other layers, wall art below the first Overhead/GM one.
            self.draw_layers(frame, self.ground_layers..self.layer_count);
            if self.walls_before >= self.layer_count {
                self.draw_walls(frame);
            }
            self.draw_marks(frame);
            // A dark map without lights is dark, too.
            if frame.light_preview && (self.light_count > 0 || frame.scene.darkness > 0.0) {
                self.draw_lights(frame);
            }
            if self.vision_count > 0 && frame.vision_from.is_some() {
                self.draw_vision(frame);
            }

            gl.disable(glow::SCISSOR_TEST);
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D_ARRAY, None);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D_ARRAY, None);
            gl.bind_vertex_array(None);
            gl.use_program(None);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
        }
    }

    /// # Safety
    /// The GL context must be current.
    pub unsafe fn delete(self) {
        let gl = &self.gl;
        // SAFETY: the GL context is current (this function's contract); deletes only objects
        // this `Gpu` created, and `self` is consumed, so none is used again.
        unsafe {
            gl.delete_program(self.ground.id);
            gl.delete_program(self.objects.id);
            gl.delete_program(self.fills.id);
            gl.delete_program(self.lights.id);
            gl.delete_program(self.terrain.id);
            gl.delete_program(self.paths.id);
            gl.delete_vertex_array(self.path_vao);
            gl.delete_buffer(self.path_vbo);
            gl.delete_vertex_array(self.wall_vao);
            gl.delete_buffer(self.wall_vbo);
            gl.delete_program(self.fluid.id);
            for f in &self.fluids {
                gl.delete_texture(f.mask);
            }
            gl.delete_texture(self.scene_clips);
            gl.delete_texture(self.selection_clips);
            gl.delete_texture(self.art_clips);
            gl.delete_program(self.underlay.id);
            gl.delete_texture(self.underlay_texture);
            gl.delete_texture(self.weights);
            for t in &self.paint_weights {
                gl.delete_texture(*t);
            }
            gl.delete_program(self.shade.id);
            gl.delete_vertex_array(self.vision_vao);
            gl.delete_buffer(self.vision_vbo);
            gl.delete_vertex_array(self.light_vao);
            gl.delete_buffer(self.light_vbo);
            for b in self.layers.iter().chain(&self.art) {
                gl.delete_vertex_array(b.fill_vao);
                gl.delete_buffer(b.fill_vbo);
                gl.delete_vertex_array(b.path_vao);
                gl.delete_buffer(b.path_vbo);
                gl.delete_vertex_array(b.object_vao);
                gl.delete_buffer(b.object_vbo);
            }
            gl.delete_vertex_array(self.empty_vao);
            gl.delete_vertex_array(self.marks_vao);
            gl.delete_buffer(self.marks_vbo);
            gl.delete_vertex_array(self.selection_vao);
            gl.delete_buffer(self.selection_vbo);
            gl.delete_texture(self.pages);
            gl.delete_texture(self.masks);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{resources::weight_layers, *};

    #[test]
    fn texture_data_is_checked_against_what_gl_reads() {
        assert!(holds(&[0; 16], 2, 2, 1, 4));
        assert!(holds(&[0; 32], 2, 2, 2, 4), "two layers");
        assert!(!holds(&[0; 15], 2, 2, 1, 4), "one byte short");
        assert!(
            !holds(&[0; 4], u32::MAX, u32::MAX, usize::MAX, 4),
            "no overflow"
        );
    }

    #[test]
    fn pure_red_becomes_gray_with_mask() {
        let image = DecodedImage {
            width: 3,
            height: 1,
            rgba: vec![
                90, 0, 0, 255, // colorable mask pixel
                90, 40, 20, 255, // brown wood: untouched
                0, 0, 0, 0, // transparent: untouched
            ],
        };
        let (rgba, mask) = split_masks(&image);
        assert_eq!(&rgba[0..4], &[90, 90, 90, 255]);
        assert_eq!(&rgba[4..8], &[90, 40, 20, 255]);
        assert_eq!(&mask[0..3], &[255, 0, 0]);
        assert_eq!(
            rgba.len(),
            (TILE * TILE * 4) as usize,
            "padded to a full slot"
        );
    }

    #[test]
    fn terrain_weights_go_four_slots_per_layer() {
        // Two samples of six slots: two layers, the second half empty.
        let weights = [1, 2, 3, 4, 5, 6, 11, 12, 13, 14, 15, 16];
        assert_eq!(
            weight_layers(6, &weights),
            [1, 2, 3, 4, 11, 12, 13, 14, 5, 6, 0, 0, 15, 16, 0, 0]
        );
    }
}
