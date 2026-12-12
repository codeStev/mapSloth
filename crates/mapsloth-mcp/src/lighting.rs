//! Lights a screenshot like a VTT shows the map: the map's darkness dims
//! it, and every light that is on brightens what it reaches (full within
//! its bright radius, half up to its dim radius), in its colour, stopped
//! by walls and closed doors.

use mapsloth_application::{lights, ports::DecodedImage};
use mapsloth_domain::{geometry::Point, scene::Scene};

/// How much of the map stays visible at full darkness.
const NIGHT_FLOOR: f64 = 0.15;

/// Lights `image`, a bake of `scene` at `ppc` pixels per cell.
pub fn light(scene: &Scene, image: &mut DecodedImage, ppc: u32) {
    let ambient = 1.0 - scene.darkness.clamp(0.0, 1.0) * (1.0 - NIGHT_FLOOR);
    let (width, height) = (image.width as usize, image.height as usize);
    // Light reaching each pixel, per colour channel.
    let mut reach = vec![[ambient; 3]; width * height];
    let ppc = f64::from(ppc);
    for light in scene.level_lights().filter(|l| l.on && l.dim > 0.0) {
        let blockers = lights::blockers_from(scene, lights::Sense::Light, light.position);
        let area = lights::lit_area(light, &blockers);
        let color = [light.color.r, light.color.g, light.color.b].map(|c| f64::from(c) / 255.0);
        let strength = light.intensity.clamp(0.0, 1.0);
        let c = light.position;
        let px = |v: f64, max: usize| ((v * ppc).max(0.0) as usize).min(max);
        for y in px(c.y - light.dim, height)..px(c.y + light.dim, height) {
            for x in px(c.x - light.dim, width)..px(c.x + light.dim, width) {
                let p = Point::new((x as f64 + 0.5) / ppc, (y as f64 + 0.5) / ppc);
                let distance = p.distance(c);
                if distance > light.dim || !inside(&area, p) {
                    continue;
                }
                let level = if distance <= light.bright { 1.0 } else { 0.5 } * strength;
                for (channel, tint) in reach[y * width + x].iter_mut().zip(color) {
                    *channel += level * tint;
                }
            }
        }
    }
    let (pixels, _) = image.rgba.as_chunks_mut::<4>();
    for (pixel, light) in pixels.iter_mut().zip(reach) {
        for (channel, amount) in pixel.iter_mut().zip(light) {
            *channel = (f64::from(*channel) * amount.min(1.0)).round() as u8;
        }
    }
}

/// Whether `p` lies inside `polygon` (even-odd rule).
fn inside(polygon: &[Point], p: Point) -> bool {
    let mut inside = false;
    let mut j = polygon.len().wrapping_sub(1);
    for (i, a) in polygon.iter().enumerate() {
        let b = polygon[j];
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

#[cfg(test)]
mod tests {
    use mapsloth_application::{
        document::{Document, new_scene},
        lights::place_light,
        ports::SequentialIdGenerator,
        walls::{self, WallSnap},
    };
    use mapsloth_domain::{command::SetDarknessCommand, wall::Blocking};

    use super::*;

    #[test]
    fn darkness_dims_and_lights_brighten_up_to_walls() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let editor = doc.editor_mut();
        editor
            .execute(&SetDarknessCommand { darkness: 1.0 })
            .unwrap();
        place_light(editor, &mut ids, Point::new(2.0, 2.0), None).unwrap();
        // A wall at x = 4 shadows what lies behind it.
        let wall = [Point::new(4.0, 0.0), Point::new(4.0, 10.0)].map(WallSnap::Grid);
        walls::add_wall(editor, &mut ids, &wall, Blocking::WALL).unwrap();
        let mut image = DecodedImage {
            width: 100,
            height: 100,
            rgba: vec![200; 100 * 100 * 4],
        };
        light(doc.scene(), &mut image, 10);
        let at = |x: u32, y: u32| image.rgba[((y * 100 + x) * 4) as usize];
        assert!(at(20, 20) > 150, "lit next to the light: {}", at(20, 20));
        assert!(at(45, 20) < 50, "behind the wall: {}", at(45, 20));
        assert!(at(90, 90) < 50, "far away: {}", at(90, 90));
    }
}
