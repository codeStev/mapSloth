//! Shared scene, camera script, statistics and textures for the render
//! benchmarks, so every framework draws exactly the same thing.
//!
//! Env vars (all benchmarks):
//!   SPRITES=20000 UNIQUE=200 WALLS=500 LIGHTS=200 PHASE_SECS=6
//!   PACKS_DIR=<dir>   sample real object textures from .dungeondraft_pack files
//!   INTERACTIVE=1     no scripted camera, no report

pub use image;

pub mod camera;
pub mod driver;
#[cfg(feature = "gl")]
pub mod gl;
pub mod gpu;
pub mod scene;
pub mod textures;

pub use camera::{Camera, PHASES};
pub use driver::{Driver, Tick};
pub use scene::{Light, Scene, Sprite, WORLD};
pub use textures::{Atlas, AtlasRegion};

pub fn env<T: std::str::FromStr>(name: &str, default: T) -> T {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

/// Generates the standard benchmark scene from the env vars.
pub fn standard_scene() -> Scene {
    Scene::generate(
        env("SPRITES", 20_000),
        env("UNIQUE", 200),
        env("WALLS", 500),
        env("LIGHTS", 200),
    )
}

/// Corners of a rotated sprite in world units: top-left, top-right,
/// bottom-right, bottom-left (before rotation).
pub fn sprite_corners(s: &Sprite) -> [(f32, f32); 4] {
    let h = s.size / 2.0;
    let (sin, cos) = s.rotation.to_radians().sin_cos();
    [(-h, -h), (h, -h), (h, h), (-h, h)].map(|(x, y)| (s.x + x * cos - y * sin, s.y + x * sin + y * cos))
}

/// Light outline as a polygon in world units.
pub fn light_polygon(l: &Light, segments: usize) -> Vec<(f32, f32)> {
    (0..segments)
        .map(|k| {
            let a = k as f32 / segments as f32 * std::f32::consts::TAU;
            (l.x + a.cos() * l.radius, l.y + a.sin() * l.radius)
        })
        .collect()
}
