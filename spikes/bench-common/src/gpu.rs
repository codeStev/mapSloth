//! GPU-resident sprite/light instances and the WGSL shader shared by the
//! custom-pipeline variants (egui callback, iced shader widget).
//!
//! All instances are uploaded once; per frame only the 32-byte camera
//! uniform changes. One instanced draw renders all sprites in placement
//! order from a 2D texture array (one layer per atlas page).

use bytemuck::{Pod, Zeroable};
use image::{RgbaImage, imageops};

use crate::{Atlas, Camera, Scene};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct CameraUniform {
    pub center: [f32; 2],
    pub zoom: f32,
    pub _pad0: f32,
    /// Viewport size in logical pixels.
    pub viewport: [f32; 2],
    pub _pad1: [f32; 2],
}

impl CameraUniform {
    pub fn new(cam: Camera, viewport: (f32, f32)) -> Self {
        Self {
            center: [cam.center.0, cam.center.1],
            zoom: cam.zoom,
            _pad0: 0.0,
            viewport: [viewport.0, viewport.1],
            _pad1: [0.0; 2],
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct SpriteInstance {
    pub pos: [f32; 2],
    pub size: f32,
    pub rotation: f32,
    pub uv_min: [f32; 2],
    pub uv_max: [f32; 2],
    pub layer: u32,
    pub _pad: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct LightInstance {
    pub pos: [f32; 2],
    pub radius: f32,
    pub intensity: f32,
    pub color: [f32; 4],
}

pub fn sprite_instances(scene: &Scene, atlas: &Atlas) -> Vec<SpriteInstance> {
    scene
        .sprites
        .iter()
        .map(|s| {
            let r = atlas.regions[s.texture as usize % atlas.regions.len()];
            SpriteInstance {
                pos: [s.x, s.y],
                size: s.size,
                rotation: s.rotation.to_radians(),
                uv_min: r.uv_min,
                uv_max: r.uv_max,
                layer: r.page,
                _pad: 0,
            }
        })
        .collect()
}

pub fn light_instances(scene: &Scene) -> Vec<LightInstance> {
    scene
        .lights
        .iter()
        .map(|l| LightInstance {
            pos: [l.x, l.y],
            radius: l.radius,
            intensity: 0.35,
            color: hue_to_rgb(l.hue),
        })
        .collect()
}

/// Warm light colors (hue 0..1, full saturation, light).
pub fn hue_to_rgb(h: f32) -> [f32; 4] {
    let f = |n: f32| {
        let k = (n + h * 12.0) % 12.0;
        0.6 - 0.36 * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    };
    [f(0.0), f(8.0), f(4.0), 1.0]
}

/// Mip chain for one atlas page, limited so a tile never gets smaller than
/// 4 px (avoids bleeding between neighbouring tiles).
pub fn mip_chain(atlas: &Atlas, page: usize) -> Vec<RgbaImage> {
    let levels = (atlas.tile as f32).log2() as u32 - 1;
    let mut out = vec![atlas.pages[page].clone()];
    for _ in 1..levels {
        let prev = out.last().unwrap();
        let (w, h) = (prev.width() / 2, prev.height() / 2);
        if w == 0 || h == 0 {
            break;
        }
        out.push(imageops::resize(prev, w, h, imageops::FilterType::Triangle));
    }
    out
}

pub const SHADER: &str = r#"
struct Cam { center: vec2<f32>, zoom: f32, _p0: f32, viewport: vec2<f32>, _p1: vec2<f32> };
@group(0) @binding(0) var<uniform> cam: Cam;
@group(0) @binding(1) var pages: texture_2d_array<f32>;
@group(0) @binding(2) var samp: sampler;

fn to_clip(world: vec2<f32>) -> vec4<f32> {
    let screen = cam.viewport * 0.5 + (world - cam.center) * cam.zoom;
    let ndc = screen / cam.viewport * 2.0 - 1.0;
    return vec4<f32>(ndc.x, -ndc.y, 0.0, 1.0);
}

fn corner(i: u32) -> vec2<f32> {
    var c = array<vec2<f32>, 6>(
        vec2(-0.5, -0.5), vec2(0.5, -0.5), vec2(0.5, 0.5),
        vec2(-0.5, -0.5), vec2(0.5, 0.5), vec2(-0.5, 0.5));
    return c[i];
}

struct SpriteOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) layer: u32,
};

@vertex
fn vs_sprite(
    @builtin(vertex_index) vi: u32,
    @location(0) pos: vec2<f32>, @location(1) size: f32, @location(2) rot: f32,
    @location(3) uv_min: vec2<f32>, @location(4) uv_max: vec2<f32>, @location(5) layer: u32,
) -> SpriteOut {
    let c = corner(vi);
    let l = c * size;
    let cs = cos(rot);
    let sn = sin(rot);
    var o: SpriteOut;
    o.clip = to_clip(pos + vec2(l.x * cs - l.y * sn, l.x * sn + l.y * cs));
    o.uv = mix(uv_min, uv_max, c + vec2(0.5));
    o.layer = layer;
    return o;
}

@fragment
fn fs_sprite(v: SpriteOut) -> @location(0) vec4<f32> {
    let c = textureSample(pages, samp, v.uv, v.layer);
    return vec4(c.rgb * c.a, c.a);
}

struct LightOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_light(
    @builtin(vertex_index) vi: u32,
    @location(0) pos: vec2<f32>, @location(1) radius: f32, @location(2) intensity: f32,
    @location(3) color: vec4<f32>,
) -> LightOut {
    let c = corner(vi) * 2.0;
    var o: LightOut;
    o.clip = to_clip(pos + c * radius);
    o.local = c;
    o.color = vec4(color.rgb * intensity, 1.0);
    return o;
}

// Additive blending: soft radial falloff.
@fragment
fn fs_light(v: LightOut) -> @location(0) vec4<f32> {
    let d = length(v.local);
    let f = clamp(1.0 - d, 0.0, 1.0);
    return vec4(v.color.rgb * f * f, 0.0);
}
"#;
