//! OpenGL (3.3 core / ES 3.0) version of the instanced map renderer, for
//! frameworks that hand out a GL context (Slint underlay, GTK4 GLArea).
//! Same design as the wgpu one: instances uploaded once, one draw call for
//! all sprites (texture array), one additive draw call for lights.

use glow::HasContext;

use crate::{
    Atlas, Scene,
    gpu::{self, CameraUniform, LightInstance, SpriteInstance},
};

const SPRITE_VS: &str = r#"
layout(location = 0) in vec2 pos;
layout(location = 1) in float size;
layout(location = 2) in float rot;
layout(location = 3) in vec2 uv_min;
layout(location = 4) in vec2 uv_max;
layout(location = 5) in uint layer;
uniform vec2 u_center;
uniform float u_zoom;
uniform vec2 u_viewport;
out vec2 v_uv;
flat out uint v_layer;
const vec2 C[6] = vec2[6](vec2(-0.5, -0.5), vec2(0.5, -0.5), vec2(0.5, 0.5),
                          vec2(-0.5, -0.5), vec2(0.5, 0.5), vec2(-0.5, 0.5));
void main() {
    vec2 c = C[gl_VertexID];
    vec2 l = c * size;
    float cs = cos(rot), sn = sin(rot);
    vec2 world = pos + vec2(l.x * cs - l.y * sn, l.x * sn + l.y * cs);
    vec2 screen = u_viewport * 0.5 + (world - u_center) * u_zoom;
    vec2 ndc = screen / u_viewport * 2.0 - 1.0;
    gl_Position = vec4(ndc.x, -ndc.y, 0.0, 1.0);
    v_uv = mix(uv_min, uv_max, c + 0.5);
    v_layer = layer;
}
"#;

const SPRITE_FS: &str = r#"
uniform highp sampler2DArray u_pages;
in vec2 v_uv;
flat in uint v_layer;
out vec4 o;
void main() {
    vec4 c = texture(u_pages, vec3(v_uv, float(v_layer)));
    o = vec4(c.rgb * c.a, c.a);
}
"#;

const LIGHT_VS: &str = r#"
layout(location = 0) in vec2 pos;
layout(location = 1) in float radius;
layout(location = 2) in float intensity;
layout(location = 3) in vec4 color;
uniform vec2 u_center;
uniform float u_zoom;
uniform vec2 u_viewport;
out vec2 v_local;
out vec3 v_color;
const vec2 C[6] = vec2[6](vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(1.0, 1.0),
                          vec2(-1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, 1.0));
void main() {
    vec2 c = C[gl_VertexID];
    vec2 screen = u_viewport * 0.5 + (pos + c * radius - u_center) * u_zoom;
    vec2 ndc = screen / u_viewport * 2.0 - 1.0;
    gl_Position = vec4(ndc.x, -ndc.y, 0.0, 1.0);
    v_local = c;
    v_color = color.rgb * intensity;
}
"#;

const LIGHT_FS: &str = r#"
in vec2 v_local;
in vec3 v_color;
out vec4 o;
void main() {
    float f = clamp(1.0 - length(v_local), 0.0, 1.0);
    o = vec4(v_color * f * f, 0.0);
}
"#;

struct Program {
    id: glow::Program,
    center: Option<glow::UniformLocation>,
    zoom: Option<glow::UniformLocation>,
    viewport: Option<glow::UniformLocation>,
}

pub struct GlMap {
    sprite: Program,
    light: Program,
    sprite_vao: glow::VertexArray,
    light_vao: glow::VertexArray,
    texture: glow::Texture,
    sprite_count: i32,
    light_count: i32,
}

unsafe fn compile(gl: &glow::Context, header: &str, vs: &str, fs: &str) -> Program {
    unsafe {
        let program = gl.create_program().unwrap();
        for (kind, src) in [(glow::VERTEX_SHADER, vs), (glow::FRAGMENT_SHADER, fs)] {
            let shader = gl.create_shader(kind).unwrap();
            gl.shader_source(shader, &format!("{header}{src}"));
            gl.compile_shader(shader);
            assert!(gl.get_shader_compile_status(shader), "{}", gl.get_shader_info_log(shader));
            gl.attach_shader(program, shader);
        }
        gl.link_program(program);
        assert!(gl.get_program_link_status(program), "{}", gl.get_program_info_log(program));
        Program {
            center: gl.get_uniform_location(program, "u_center"),
            zoom: gl.get_uniform_location(program, "u_zoom"),
            viewport: gl.get_uniform_location(program, "u_viewport"),
            id: program,
        }
    }
}

/// Float attribute `(location, components, byte offset)` with divisor 1.
unsafe fn instance_attrs(gl: &glow::Context, stride: i32, floats: &[(u32, i32, i32)], uint: Option<(u32, i32)>) {
    unsafe {
        for &(loc, n, off) in floats {
            gl.enable_vertex_attrib_array(loc);
            gl.vertex_attrib_pointer_f32(loc, n, glow::FLOAT, false, stride, off);
            gl.vertex_attrib_divisor(loc, 1);
        }
        if let Some((loc, off)) = uint {
            gl.enable_vertex_attrib_array(loc);
            gl.vertex_attrib_pointer_i32(loc, 1, glow::UNSIGNED_INT, stride, off);
            gl.vertex_attrib_divisor(loc, 1);
        }
    }
}

impl GlMap {
    /// # Safety
    /// The GL context must be current.
    pub unsafe fn new(gl: &glow::Context, scene: &Scene, atlas: &Atlas) -> Self {
        unsafe {
            let header = if gl.version().is_embedded {
                "#version 300 es\nprecision highp float;\nprecision highp int;\n"
            } else {
                "#version 330 core\n"
            };
            let sprite = compile(gl, header, SPRITE_VS, SPRITE_FS);
            let light = compile(gl, header, LIGHT_VS, LIGHT_FS);

            // Texture array with mips.
            let (w, h) = atlas.pages[0].dimensions();
            let mips: Vec<_> = (0..atlas.pages.len()).map(|p| gpu::mip_chain(atlas, p)).collect();
            let texture = gl.create_texture().unwrap();
            gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(texture));
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            for level in 0..mips[0].len() {
                let (lw, lh) = (w >> level, h >> level);
                let mut data = Vec::with_capacity((lw * lh * 4) as usize * mips.len());
                for chain in &mips {
                    data.extend_from_slice(chain[level].as_raw());
                }
                gl.tex_image_3d(
                    glow::TEXTURE_2D_ARRAY,
                    level as i32,
                    glow::RGBA8 as i32,
                    lw as i32,
                    lh as i32,
                    mips.len() as i32,
                    0,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    glow::PixelUnpackData::Slice(Some(&data)),
                );
            }
            gl.tex_parameter_i32(glow::TEXTURE_2D_ARRAY, glow::TEXTURE_MAX_LEVEL, mips[0].len() as i32 - 1);
            gl.tex_parameter_i32(glow::TEXTURE_2D_ARRAY, glow::TEXTURE_MIN_FILTER, glow::LINEAR_MIPMAP_LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D_ARRAY, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D_ARRAY, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D_ARRAY, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);

            let sprites = gpu::sprite_instances(scene, atlas);
            let sprite_vao = gl.create_vertex_array().unwrap();
            gl.bind_vertex_array(Some(sprite_vao));
            let vbo = gl.create_buffer().unwrap();
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytemuck::cast_slice(&sprites), glow::STATIC_DRAW);
            instance_attrs(
                gl,
                std::mem::size_of::<SpriteInstance>() as i32,
                &[(0, 2, 0), (1, 1, 8), (2, 1, 12), (3, 2, 16), (4, 2, 24)],
                Some((5, 32)),
            );

            let lights = gpu::light_instances(scene);
            let light_vao = gl.create_vertex_array().unwrap();
            gl.bind_vertex_array(Some(light_vao));
            let vbo = gl.create_buffer().unwrap();
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytemuck::cast_slice(&lights), glow::STATIC_DRAW);
            instance_attrs(
                gl,
                std::mem::size_of::<LightInstance>() as i32,
                &[(0, 2, 0), (1, 1, 8), (2, 1, 12), (3, 4, 16)],
                None,
            );
            gl.bind_vertex_array(None);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
            gl.bind_texture(glow::TEXTURE_2D_ARRAY, None);

            Self {
                sprite,
                light,
                sprite_vao,
                light_vao,
                texture,
                sprite_count: sprites.len() as i32,
                light_count: lights.len() as i32,
            }
        }
    }

    /// Clears the given viewport (physical pixels) and draws the map.
    /// Leaves VAO, program and texture bindings reset to 0.
    ///
    /// # Safety
    /// The GL context must be current.
    pub unsafe fn draw(&self, gl: &glow::Context, cam: CameraUniform, viewport_px: (i32, i32, i32, i32)) {
        unsafe {
            let (x, y, w, h) = viewport_px;
            gl.viewport(x, y, w, h);
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::STENCIL_TEST);
            gl.clear_color(0.118, 0.165, 0.118, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
            gl.enable(glow::BLEND);

            for (program, vao, count, blend_dst) in [
                (&self.sprite, self.sprite_vao, self.sprite_count, glow::ONE_MINUS_SRC_ALPHA),
                (&self.light, self.light_vao, self.light_count, glow::ONE),
            ] {
                gl.use_program(Some(program.id));
                gl.uniform_2_f32(program.center.as_ref(), cam.center[0], cam.center[1]);
                gl.uniform_1_f32(program.zoom.as_ref(), cam.zoom);
                gl.uniform_2_f32(program.viewport.as_ref(), cam.viewport[0], cam.viewport[1]);
                gl.blend_func(glow::ONE, blend_dst);
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(self.texture));
                gl.bind_vertex_array(Some(vao));
                gl.draw_arrays_instanced(glow::TRIANGLES, 0, 6, count);
            }

            if crate::env("VERIFY", 0) == 1 {
                verify_pixels(gl, viewport_px);
            }
            gl.bind_vertex_array(None);
            gl.use_program(None);
            gl.bind_texture(glow::TEXTURE_2D_ARRAY, None);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
        }
    }
}

/// Reads back the framebuffer once per second and prints how many pixels
/// differ from the clear color: proof that sprites were actually drawn.
unsafe fn verify_pixels(gl: &glow::Context, (x, y, w, h): (i32, i32, i32, i32)) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    if LAST.swap(now, Ordering::Relaxed) == now {
        return;
    }
    let mut buf = vec![0u8; (w * h * 4) as usize];
    unsafe {
        gl.read_pixels(x, y, w, h, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut buf)));
    }
    let bg = buf[..4].to_vec();
    let differing = buf.chunks_exact(4).filter(|p| p[..3] != bg[..3]).count();
    println!(
        "verify: {:.1}% of {}x{} px differ from background {:?}",
        differing as f32 * 100.0 / (w * h) as f32,
        w,
        h,
        &bg[..3]
    );
}
