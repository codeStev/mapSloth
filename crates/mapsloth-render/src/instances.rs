//! Scene → GPU instance data. Pure, so it's testable without a GPU.

use mapsloth_domain::scene::{ContentHash, Scene};

/// Floats per object instance: center (2), half size (2), rotation in
/// radians (1), premultiplied RGBA (4), padding (1).
pub const FLOATS_PER_OBJECT: usize = 10;

/// Size of a placeholder object in grid cells at scale 1. Real asset sizes
/// come with the asset store (M2).
const PLACEHOLDER_CELLS: f64 = 1.0;

/// Instance data for every object on a visible layer, bottom to top: layers
/// in order, objects in draw order within their layer. Layer opacity is
/// applied to the color.
pub fn object_instances(scene: &Scene) -> Vec<f32> {
    let mut out = Vec::with_capacity(scene.objects.len() * FLOATS_PER_OBJECT);
    for layer in scene.layers.iter().filter(|l| l.visible) {
        for o in scene.objects.iter().filter(|o| o.layer == layer.id) {
            let t = &o.transform;
            let [r, g, b] = placeholder_color(&o.asset);
            let a = (0.9 * layer.opacity) as f32;
            out.extend_from_slice(&[
                t.position.x as f32,
                t.position.y as f32,
                (PLACEHOLDER_CELLS * t.scale.x / 2.0) as f32,
                (PLACEHOLDER_CELLS * t.scale.y / 2.0) as f32,
                t.rotation.to_radians() as f32,
                r * a,
                g * a,
                b * a,
                a,
                0.0,
            ]);
        }
    }
    out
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
