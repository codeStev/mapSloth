//! OpenGL 3.3 core / ES 3.0 resources and drawing (ADR-0021).

use std::ffi::{CStr, c_void};

use glow::HasContext;
use mapsloth_application::ports::ViewportFrame;
use mapsloth_domain::scene::GridKind;

use crate::instances::FLOATS_PER_OBJECT;

const CAMERA: &str = r#"
uniform vec2 u_center;
uniform float u_zoom;
uniform vec2 u_viewport;
const vec2 C[6] = vec2[6](vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(1.0, 1.0),
                          vec2(-1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, 1.0));
vec4 to_clip(vec2 world) {
    vec2 ndc = (world - u_center) * u_zoom / (u_viewport * 0.5);
    return vec4(ndc.x, -ndc.y, 0.0, 1.0);
}
"#;

/// Map background, grid and border: one full-viewport quad, computed per pixel.
const GROUND_VS: &str = r#"
out vec2 v_world;
void main() {
    vec2 c = C[gl_VertexID];
    gl_Position = vec4(c, 0.0, 1.0);
    v_world = u_center + vec2(c.x, -c.y) * u_viewport * 0.5 / u_zoom;
}
"#;
const GROUND_FS: &str = r#"
uniform float u_zoom;
uniform vec2 u_map_size;
uniform float u_square_grid;
in vec2 v_world;
out vec4 o;
void main() {
    vec2 px = fwidth(v_world);
    bool inside = all(greaterThanEqual(v_world, vec2(0.0))) && all(lessThanEqual(v_world, u_map_size));
    vec3 color = inside ? vec3(0.16, 0.20, 0.16) : vec3(0.09, 0.10, 0.11);
    if (inside && u_square_grid > 0.5) {
        vec2 d = abs(fract(v_world + 0.5) - 0.5) / px;
        float line = 1.0 - clamp(min(d.x, d.y), 0.0, 1.0);
        float fade = smoothstep(4.0, 10.0, u_zoom);
        color = mix(color, vec3(0.32, 0.38, 0.32), line * fade * 0.8);
    }
    if (inside) {
        vec2 e = min(v_world, u_map_size - v_world) / px;
        color = mix(color, vec3(0.58, 0.66, 0.58), 1.0 - clamp(min(e.x, e.y) - 1.0, 0.0, 1.0));
    }
    o = vec4(color, 1.0);
}
"#;

/// Objects: rotated rounded tiles with a light border (placeholders until M2).
const OBJECT_VS: &str = r#"
layout(location = 0) in vec2 center;
layout(location = 1) in vec2 half_size;
layout(location = 2) in float rotation;
layout(location = 3) in vec4 color;
out vec2 v_local;
out vec2 v_half_px;
out vec4 v_color;
void main() {
    vec2 c = C[gl_VertexID];
    vec2 l = c * half_size;
    float cs = cos(rotation), sn = sin(rotation);
    gl_Position = to_clip(center + vec2(l.x * cs - l.y * sn, l.x * sn + l.y * cs));
    v_local = c;
    v_half_px = half_size * u_zoom;
    v_color = color;
}
"#;
const OBJECT_FS: &str = r#"
uniform float u_outline;
in vec2 v_local;
in vec2 v_half_px;
in vec4 v_color;
out vec4 o;
void main() {
    vec2 edge = (1.0 - abs(v_local)) * v_half_px;
    float d = min(edge.x, edge.y);
    float border = 1.0 - smoothstep(1.0, 2.0, d);
    vec4 fill = v_color * 0.85;
    vec4 line = vec4(min(v_color.rgb * 1.5, vec3(v_color.a)), v_color.a);
    if (u_outline > 0.5) {
        // Selection: a 2.5 px outline along the inside of the object edge.
        float ring = 1.0 - smoothstep(2.5, 3.5, d);
        if (ring <= 0.0) discard;
        o = v_color * ring;
        return;
    }
    o = mix(fill, line, border);
}
"#;

struct Program {
    id: glow::Program,
    center: Option<glow::UniformLocation>,
    zoom: Option<glow::UniformLocation>,
    viewport: Option<glow::UniformLocation>,
}

pub struct Gpu {
    gl: glow::Context,
    ground: Program,
    map_size: Option<glow::UniformLocation>,
    square_grid: Option<glow::UniformLocation>,
    objects: Program,
    outline: Option<glow::UniformLocation>,
    empty_vao: glow::VertexArray,
    object_vao: glow::VertexArray,
    object_vbo: glow::Buffer,
    object_count: i32,
    selection_vao: glow::VertexArray,
    selection_vbo: glow::Buffer,
    selection_count: i32,
}

unsafe fn compile(gl: &glow::Context, header: &str, vs: &str, fs: &str) -> Result<Program, String> {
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
                return Err(format!("shader: {}", gl.get_shader_info_log(shader)));
            }
            gl.attach_shader(program, shader);
            gl.delete_shader(shader);
        }
        gl.link_program(program);
        if !gl.get_program_link_status(program) {
            return Err(format!("program: {}", gl.get_program_info_log(program)));
        }
        Ok(Program {
            center: gl.get_uniform_location(program, "u_center"),
            zoom: gl.get_uniform_location(program, "u_zoom"),
            viewport: gl.get_uniform_location(program, "u_viewport"),
            id: program,
        })
    }
}

unsafe fn upload(gl: &glow::Context, vbo: glow::Buffer, data: &[f32]) {
    let bytes: Vec<u8> = data.iter().flat_map(|f| f.to_ne_bytes()).collect();
    unsafe {
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
        gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &bytes, glow::DYNAMIC_DRAW);
        gl.bind_buffer(glow::ARRAY_BUFFER, None);
    }
}

/// A vertex array reading per-instance object data from a new buffer.
unsafe fn instance_buffer(gl: &glow::Context) -> Result<(glow::VertexArray, glow::Buffer), String> {
    unsafe {
        let vao = gl.create_vertex_array()?;
        let vbo = gl.create_buffer()?;
        gl.bind_vertex_array(Some(vao));
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
        let stride = (FLOATS_PER_OBJECT * 4) as i32;
        for (location, size, offset) in [(0, 2, 0), (1, 2, 8), (2, 1, 16), (3, 4, 20)] {
            gl.enable_vertex_attrib_array(location);
            gl.vertex_attrib_pointer_f32(location, size, glow::FLOAT, false, stride, offset);
            gl.vertex_attrib_divisor(location, 1);
        }
        gl.bind_vertex_array(None);
        gl.bind_buffer(glow::ARRAY_BUFFER, None);
        Ok((vao, vbo))
    }
}

impl Gpu {
    /// # Safety
    /// The GL context must be current.
    pub unsafe fn new(get_proc_address: &dyn Fn(&CStr) -> *const c_void) -> Result<Self, String> {
        unsafe {
            let gl = glow::Context::from_loader_function_cstr(|name| get_proc_address(name));
            let header = if gl.version().is_embedded {
                "#version 300 es\nprecision highp float;\n"
            } else {
                "#version 330 core\n"
            };
            let ground = compile(&gl, header, GROUND_VS, GROUND_FS)?;
            let map_size = gl.get_uniform_location(ground.id, "u_map_size");
            let square_grid = gl.get_uniform_location(ground.id, "u_square_grid");
            let objects = compile(&gl, header, OBJECT_VS, OBJECT_FS)?;

            let outline = gl.get_uniform_location(objects.id, "u_outline");
            let empty_vao = gl.create_vertex_array()?;
            let (object_vao, object_vbo) = instance_buffer(&gl)?;
            let (selection_vao, selection_vbo) = instance_buffer(&gl)?;
            Ok(Self {
                gl,
                ground,
                map_size,
                square_grid,
                objects,
                outline,
                empty_vao,
                object_vao,
                object_vbo,
                object_count: 0,
                selection_vao,
                selection_vbo,
                selection_count: 0,
            })
        }
    }

    /// # Safety
    /// The GL context must be current.
    pub unsafe fn upload_objects(&mut self, data: &[f32]) {
        unsafe { upload(&self.gl, self.object_vbo, data) };
        self.object_count = (data.len() / FLOATS_PER_OBJECT) as i32;
    }

    /// # Safety
    /// The GL context must be current.
    pub unsafe fn upload_selection(&mut self, data: &[f32]) {
        unsafe { upload(&self.gl, self.selection_vbo, data) };
        self.selection_count = (data.len() / FLOATS_PER_OBJECT) as i32;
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

    /// Draws into `frame.rect_px` and restores the GL state the UI relies on.
    ///
    /// # Safety
    /// The GL context must be current.
    pub unsafe fn draw(&self, frame: &ViewportFrame) {
        let gl = &self.gl;
        let [x, y, w, h] = frame.rect_px;
        unsafe {
            gl.viewport(x, y, w, h);
            gl.enable(glow::SCISSOR_TEST);
            gl.scissor(x, y, w, h);
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::STENCIL_TEST);

            gl.disable(glow::BLEND);
            self.set_camera(&self.ground, frame);
            let size = frame.scene.size;
            gl.uniform_2_f32(self.map_size.as_ref(), size.x as f32, size.y as f32);
            let square = frame.scene.grid.kind == GridKind::Square;
            gl.uniform_1_f32(self.square_grid.as_ref(), if square { 1.0 } else { 0.0 });
            gl.bind_vertex_array(Some(self.empty_vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 6);

            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            self.set_camera(&self.objects, frame);
            for (vao, count, outline) in [
                (self.object_vao, self.object_count, 0.0),
                (self.selection_vao, self.selection_count, 1.0),
            ] {
                if count > 0 {
                    gl.uniform_1_f32(self.outline.as_ref(), outline);
                    gl.bind_vertex_array(Some(vao));
                    gl.draw_arrays_instanced(glow::TRIANGLES, 0, 6, count);
                }
            }

            gl.disable(glow::SCISSOR_TEST);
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
        unsafe {
            gl.delete_program(self.ground.id);
            gl.delete_program(self.objects.id);
            gl.delete_vertex_array(self.empty_vao);
            gl.delete_vertex_array(self.object_vao);
            gl.delete_buffer(self.object_vbo);
            gl.delete_vertex_array(self.selection_vao);
            gl.delete_buffer(self.selection_vbo);
        }
    }
}
