//! Scene → GPU instance data. Pure, so it's testable without a GPU.

use std::collections::HashSet;

use mapsloth_domain::{
    id::ObjectId,
    scene::{ContentHash, PLACEHOLDER_SIZE, PlacedObject, Scene},
};

/// Floats per object instance: center (2), half size (2), rotation in
/// radians (1), premultiplied RGBA (4), padding (1).
pub const FLOATS_PER_OBJECT: usize = 10;

/// Instance data for every object on a visible layer, bottom to top: layers
/// in order, objects in draw order within their layer. Layer opacity is
/// applied to the color.
pub fn object_instances(scene: &Scene) -> Vec<f32> {
    let mut out = Vec::with_capacity(scene.objects.len() * FLOATS_PER_OBJECT);
    for o in scene.visible_objects() {
        let opacity = scene.layer(o.layer).map_or(1.0, |l| l.opacity);
        let [r, g, b] = placeholder_color(&o.asset);
        let a = (0.9 * opacity) as f32;
        push(&mut out, o, [r * a, g * a, b * a, a]);
    }
    out
}

/// Outline instances for the selected, visible objects.
pub fn selection_instances(scene: &Scene, selection: &[ObjectId]) -> Vec<f32> {
    let selected: HashSet<ObjectId> = selection.iter().copied().collect();
    let mut out = Vec::with_capacity(selection.len() * FLOATS_PER_OBJECT);
    for o in scene.visible_objects().filter(|o| selected.contains(&o.id)) {
        push(&mut out, o, SELECTION_COLOR);
    }
    out
}

/// Highlight color of selected objects (premultiplied RGBA).
const SELECTION_COLOR: [f32; 4] = [1.0, 0.82, 0.25, 1.0];

fn push(out: &mut Vec<f32>, o: &PlacedObject, color: [f32; 4]) {
    let t = &o.transform;
    let size = t.size(PLACEHOLDER_SIZE);
    out.extend_from_slice(&[
        t.position.x as f32,
        t.position.y as f32,
        (size.x / 2.0) as f32,
        (size.y / 2.0) as f32,
        t.rotation.to_radians() as f32,
        color[0],
        color[1],
        color[2],
        color[3],
        0.0,
    ]);
}

/// A stable, distinct color per asset until real textures exist.
pub fn placeholder_color(asset: &ContentHash) -> [f32; 3] {
    let hex = asset.as_str().trim_start_matches("sha256-");
    let hue = u32::from_str_radix(&hex[..6], 16).unwrap_or(0) as f32 / 0xFF_FFFF as f32;
    hsv(hue, 0.55, 0.85)
}

fn hsv(h: f32, s: f32, v: f32) -> [f32; 3] {
    let f = |n: f32| {
        let k = (n + h * 6.0) % 6.0;
        v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)
    };
    [f(5.0), f(3.0), f(1.0)]
}

#[cfg(test)]
mod tests {
    use mapsloth_domain::{
        geometry::{Point, Transform},
        id::{LayerId, ObjectId, SceneId},
        scene::{Grid, Layer, LayerKind, PlacedObject},
    };

    use super::*;

    fn hash(n: u32) -> ContentHash {
        ContentHash::parse(&format!("sha256-{n:06x}{}", "0".repeat(58))).unwrap()
    }

    fn scene() -> Scene {
        let mut s = Scene::new(
            SceneId(1),
            "t",
            Grid::default(),
            Point::new(10.0, 10.0),
            vec![
                Layer::new(LayerId(1), "Objects", LayerKind::Objects),
                Layer::new(LayerId(2), "Overhead", LayerKind::Overhead),
            ],
        );
        for (id, layer, x) in [(1, 2, 1.0), (2, 1, 2.0), (3, 1, 3.0)] {
            s.objects.push(PlacedObject {
                id: ObjectId(id),
                layer: LayerId(layer),
                asset: hash(id as u32 * 0x30_0000),
                transform: Transform::at(Point::new(x, 0.0)),
                opaque: Default::default(),
            });
        }
        s
    }

    fn xs(data: &[f32]) -> Vec<f32> {
        data.chunks(FLOATS_PER_OBJECT).map(|c| c[0]).collect()
    }

    #[test]
    fn layers_in_order_then_objects_in_order() {
        assert_eq!(xs(&object_instances(&scene())), [2.0, 3.0, 1.0]);
    }

    #[test]
    fn hidden_layers_are_skipped_and_opacity_applies() {
        let mut s = scene();
        s.layers[1].visible = false;
        s.layers[0].opacity = 0.5;
        let data = object_instances(&s);
        assert_eq!(xs(&data), [2.0, 3.0]);
        assert!((data[8] - 0.45).abs() < 1e-6, "alpha = 0.9 * layer opacity");
    }

    #[test]
    fn selection_outlines_only_visible_selected_objects() {
        let mut s = scene();
        assert_eq!(
            xs(&selection_instances(&s, &[ObjectId(3), ObjectId(1)])),
            [3.0, 1.0]
        );
        s.layers[1].visible = false;
        assert_eq!(
            xs(&selection_instances(&s, &[ObjectId(3), ObjectId(1)])),
            [3.0]
        );
    }

    #[test]
    fn colors_are_stable_and_distinct() {
        assert_eq!(
            placeholder_color(&hash(0x123456)),
            placeholder_color(&hash(0x123456))
        );
        assert_ne!(
            placeholder_color(&hash(0x000000)),
            placeholder_color(&hash(0x800000))
        );
        for c in placeholder_color(&hash(0xabcdef)) {
            assert!((0.0..=1.0).contains(&c));
        }
    }
}
