//! Light preview → triangles: each light's lit area (clipped by walls) as a
//! fan with its radii. Like a VTT, the map is darkened and each light
//! restores it: fully inside the bright radius, half up to the dim radius.

use mapsloth_application::lights::{Sense, blockers, light_blockers, lit_area, visibility};
use mapsloth_domain::{geometry::Point, scene::Scene};

/// Floats per light vertex: world position (2), light center (2), bright
/// and dim radius (2), color (3) and intensity (1).
pub const FLOATS_PER_LIGHT_VERTEX: usize = 10;

/// Triangles for every light that is on.
pub fn light_vertices(scene: &Scene) -> Vec<f32> {
    let lights: Vec<_> = scene
        .level_lights()
        .filter(|l| l.on && l.dim > 0.0)
        .collect();
    if lights.is_empty() {
        return Vec::new();
    }
    let blockers = light_blockers(scene);
    let mut out = Vec::new();
    for light in lights {
        let o = light.position;
        let outline = lit_area(light, &blockers);
        let c = light.color;
        let rgba = [
            c.r as f32 / 255.0,
            c.g as f32 / 255.0,
            c.b as f32 / 255.0,
            light.intensity.clamp(0.0, 1.0) as f32,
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

/// Darkness the light preview shows: the map's own, or a night-like 0.55
/// in daylight (where a VTT would hardly show lights), at most 0.85 so the
/// map stays readable.
pub fn preview_darkness(darkness: f64) -> f32 {
    if darkness > 0.0 {
        darkness.min(0.85) as f32
    } else {
        0.55
    }
}

/// How far the vision preview looks, in grid units.
const VISION_RANGE: f64 = 500.0;

/// Triangles (light vertex layout, no color) covering what can be seen
/// from `origin`.
pub fn vision_vertices(scene: &Scene, origin: Point) -> Vec<f32> {
    let outline = visibility(origin, VISION_RANGE, &blockers(scene, Sense::Sight));
    let n = outline.len();
    let mut out = Vec::with_capacity(n * 3 * FLOATS_PER_LIGHT_VERTEX);
    for k in 0..n {
        for p in [origin, outline[k], outline[(k + 1) % n]] {
            out.extend_from_slice(&[
                p.x as f32, p.y as f32, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
            ]);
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

    #[test]
    fn the_preview_is_dark_enough_to_see_lights() {
        assert_eq!(preview_darkness(0.0), 0.55, "daylight previews at night");
        assert_eq!(preview_darkness(0.4), 0.4);
        assert_eq!(preview_darkness(1.0), 0.85, "pitch dark stays readable");
    }
}
