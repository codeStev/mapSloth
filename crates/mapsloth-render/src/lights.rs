//! Light preview → triangles: each light's lit area (clipped by walls) as a
//! fan with its radii, for a radial falloff in the fragment shader.

use mapsloth_application::lights::{light_blockers, visibility};
use mapsloth_domain::scene::Scene;

/// Floats per light vertex: world position (2), light center (2), bright
/// and dim radius (2), premultiplied RGBA (4).
pub const FLOATS_PER_LIGHT_VERTEX: usize = 10;

/// Triangles for every light that is on.
pub fn light_vertices(scene: &Scene) -> Vec<f32> {
    let lights: Vec<_> = scene
        .lights
        .iter()
        .filter(|l| l.on && l.dim > 0.0)
        .collect();
    if lights.is_empty() {
        return Vec::new();
    }
    let blockers = light_blockers(scene);
    let mut out = Vec::new();
    for light in lights {
        let o = light.position;
        let outline = visibility(o, light.dim, &blockers);
        let c = light.color;
        let i = light.intensity.clamp(0.0, 1.0) as f32;
        let rgba = [
            c.r as f32 / 255.0 * i,
            c.g as f32 / 255.0 * i,
            c.b as f32 / 255.0 * i,
            0.0,
        ];
        let n = outline.len();
        for k in 0..n {
            for p in [o, outline[k], outline[(k + 1) % n]] {
                out.extend_from_slice(&[
                    p.x as f32,
                    p.y as f32,
                    o.x as f32,
                    o.y as f32,
                    light.bright as f32,
                    light.dim as f32,
                    rgba[0],
                    rgba[1],
                    rgba[2],
                    rgba[3],
                ]);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use mapsloth_domain::{
        geometry::Point,
        id::{LightId, SceneId},
        light::Light,
        scene::Grid,
    };

    use super::*;

    #[test]
    fn lights_that_are_off_draw_nothing() {
        let mut scene = Scene::new(
            SceneId(1),
            "t",
            Grid::default(),
            Point::new(10.0, 10.0),
            vec![],
        );
        scene
            .lights
            .push(Light::torch(LightId(1), Point::new(5.0, 5.0)));
        let on = light_vertices(&scene);
        assert_eq!(on.len() % (3 * FLOATS_PER_LIGHT_VERTEX), 0);
        assert!(!on.is_empty());
        assert_eq!(&on[2..6], &[5.0, 5.0, 4.0, 8.0], "center and radii");
        scene.lights[0].on = false;
        assert!(light_vertices(&scene).is_empty());
    }
}
