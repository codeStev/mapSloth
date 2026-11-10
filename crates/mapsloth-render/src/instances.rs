//! Scene → GPU instance data. Pure, so it's testable without a GPU.

use std::collections::HashSet;

use mapsloth_application::ports::AssetLookup;
use mapsloth_domain::{
    color::Color,
    id::ObjectId,
    scene::{ContentHash, PlacedObject, Scene},
};

/// Floats per object instance: center (2), half size (2), rotation (1),
/// premultiplied RGBA multiplier incl. tint (4), texture UV min (2) and max
/// (2), texture layer (1, `-1` = placeholder), mask color RGB + enabled (4),
/// padding (2).
pub const FLOATS_PER_OBJECT: usize = 20;

/// Where an asset's pixels are in the texture array.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slot {
    /// Top-left UV.
    pub uv_min: [f32; 2],
    /// Bottom-right UV.
    pub uv_max: [f32; 2],
    /// Texture array layer.
    pub layer: f32,
}

/// Instance data for every object on a visible layer, bottom to top (layers
/// in order, objects in draw order). Objects without a texture `slot` are
/// drawn as colored placeholders. Layer opacity is applied.
pub fn object_instances(
    scene: &Scene,
    assets: &dyn AssetLookup,
    slot: &dyn Fn(&ContentHash) -> Option<Slot>,
) -> Vec<f32> {
    let mut out = Vec::with_capacity(scene.objects.len() * FLOATS_PER_OBJECT);
    for o in scene.visible_objects() {
        let a = scene.layer(o.layer).map_or(1.0, |l| l.opacity) as f32;
        match slot(&o.asset) {
            Some(s) => {
                let [r, g, b, t] = o.appearance.tint.map_or([1.0; 4], unit);
                let mask = o
                    .appearance
                    .mask_color
                    .filter(|_| assets.colorable(&o.asset));
                push(
                    &mut out,
                    o,
                    assets,
                    [r * a * t, g * a * t, b * a * t, a * t],
                    Some(s),
                    mask,
                );
            }
            None => {
                let [r, g, b] = placeholder_color(&o.asset);
                let a = 0.9 * a;
                push(&mut out, o, assets, [r * a, g * a, b * a, a], None, None);
            }
        }
    }
    out
}

/// A color as four floats in 0..=1.
fn unit(c: Color) -> [f32; 4] {
    [c.r, c.g, c.b, c.a].map(|v| v as f32 / 255.0)
}

/// Outline instances for the selected, visible objects.
pub fn selection_instances(
    scene: &Scene,
    assets: &dyn AssetLookup,
    selection: &[ObjectId],
) -> Vec<f32> {
    let selected: HashSet<ObjectId> = selection.iter().copied().collect();
    let mut out = Vec::with_capacity(selection.len() * FLOATS_PER_OBJECT);
    for o in scene.visible_objects().filter(|o| selected.contains(&o.id)) {
        push(&mut out, o, assets, SELECTION_COLOR, None, None);
    }
    out
}

/// Highlight color of selected objects (premultiplied RGBA).
const SELECTION_COLOR: [f32; 4] = [1.0, 0.82, 0.25, 1.0];

fn push(
    out: &mut Vec<f32>,
    o: &PlacedObject,
    assets: &dyn AssetLookup,
    color: [f32; 4],
    slot: Option<Slot>,
    mask: Option<Color>,
) {
    let t = &o.transform;
    let size = t.size(assets.base_size(&o.asset));
    let (mut uv_min, mut uv_max, layer) = slot.map_or(([0.0; 2], [1.0; 2], -1.0), |s| {
        (s.uv_min, s.uv_max, s.layer)
    });
    if t.mirror {
        std::mem::swap(&mut uv_min[0], &mut uv_max[0]);
    }
    let mask_rgb = mask.map_or([0.0; 4], unit);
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
        uv_min[0],
        uv_min[1],
        uv_max[0],
        uv_max[1],
        layer,
        mask_rgb[0],
        mask_rgb[1],
        mask_rgb[2],
        if mask.is_some() { 1.0 } else { 0.0 },
        0.0,
        0.0,
    ]);
}

/// A stable, distinct color per asset for placeholders (no texture yet, or
/// the asset is missing from the library).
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
    use std::sync::Arc;

    use mapsloth_application::ports::{DecodedImage, NoAssets};
    use mapsloth_domain::{
        geometry::{Point, Transform},
        id::{LayerId, SceneId},
        scene::{Grid, Layer, LayerKind},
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
                appearance: Default::default(),
                opaque: Default::default(),
            });
        }
        s
    }

    fn field(data: &[f32], i: usize) -> Vec<f32> {
        data.chunks(FLOATS_PER_OBJECT).map(|c| c[i]).collect()
    }

    /// Asset 2 is 2 × 1 cells.
    struct Sizes;
    impl AssetLookup for Sizes {
        fn base_size(&self, h: &ContentHash) -> Point {
            if *h == hash(2 * 0x30_0000) {
                Point::new(2.0, 1.0)
            } else {
                Point::new(1.0, 1.0)
            }
        }
        fn texture(&self, _: &ContentHash) -> Option<Arc<DecodedImage>> {
            None
        }
        fn colorable(&self, h: &ContentHash) -> bool {
            *h == hash(2 * 0x30_0000)
        }
    }

    #[test]
    fn tint_and_mask_color_reach_the_instance() {
        let mut s = scene();
        for o in &mut s.objects {
            o.appearance.tint = Some(Color::rgb(255, 0, 0));
            o.appearance.mask_color = Some(Color::rgb(0, 0, 255));
        }
        let slot = Slot {
            uv_min: [0.0; 2],
            uv_max: [1.0; 2],
            layer: 0.0,
        };
        let data = object_instances(&s, &Sizes, &|_| Some(slot));
        assert_eq!(&data[5..9], &[1.0, 0.0, 0.0, 1.0], "tinted red");
        assert_eq!(&data[14..18], &[0.0, 0.0, 1.0, 1.0], "colorable: mask on");
        assert_eq!(field(&data, 17), [1.0, 0.0, 0.0], "only colorable assets");
    }

    #[test]
    fn layers_in_order_then_objects_in_order() {
        assert_eq!(
            field(&object_instances(&scene(), &NoAssets, &|_| None), 0),
            [2.0, 3.0, 1.0]
        );
    }

    #[test]
    fn hidden_layers_are_skipped_and_opacity_applies() {
        let mut s = scene();
        s.layers[1].visible = false;
        s.layers[0].opacity = 0.5;
        let data = object_instances(&s, &NoAssets, &|_| None);
        assert_eq!(field(&data, 0), [2.0, 3.0]);
        assert!((data[8] - 0.45).abs() < 1e-6, "alpha = 0.9 * layer opacity");
    }

    #[test]
    fn textured_objects_use_their_slot_and_real_size() {
        let slot = Slot {
            uv_min: [0.1, 0.2],
            uv_max: [0.3, 0.4],
            layer: 2.0,
        };
        let textured = hash(2 * 0x30_0000);
        let data = object_instances(&scene(), &Sizes, &|h| (*h == textured).then_some(slot));
        assert_eq!(
            field(&data, 13),
            [2.0, -1.0, -1.0],
            "only the textured one has a layer"
        );
        assert_eq!((data[2], data[3]), (1.0, 0.5), "half size of a 2 × 1 asset");
        assert_eq!(&data[9..13], &[0.1, 0.2, 0.3, 0.4]);
    }

    #[test]
    fn mirroring_flips_the_texture() {
        let mut s = scene();
        s.objects[1].transform.mirror = true;
        let slot = Slot {
            uv_min: [0.1, 0.2],
            uv_max: [0.3, 0.4],
            layer: 0.0,
        };
        let data = object_instances(&s, &NoAssets, &|_| Some(slot));
        assert_eq!((data[9], data[11]), (0.3, 0.1));
    }

    #[test]
    fn selection_outlines_only_visible_selected_objects() {
        let mut s = scene();
        assert_eq!(
            field(
                &selection_instances(&s, &NoAssets, &[ObjectId(3), ObjectId(1)]),
                0
            ),
            [3.0, 1.0]
        );
        s.layers[1].visible = false;
        assert_eq!(
            field(
                &selection_instances(&s, &NoAssets, &[ObjectId(3), ObjectId(1)]),
                0
            ),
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
    }
}
