//! Scene → GPU instance data. Pure, so it's testable without a GPU.

use std::{collections::HashSet, f64::consts::PI};

use mapsloth_application::{marks, ports::AssetLookup, tiles};
use mapsloth_domain::{
    color::Color,
    door::DoorState,
    id::ObjectId,
    scene::{ContentHash, Layer, PlacedObject, Scene},
    wall::OneWay,
};

/// Floats per object instance: center (2), half size (2), rotation (1),
/// premultiplied RGBA multiplier incl. tint (4), texture UV min (2) and max
/// (2), texture layer (1, `-1` = placeholder), mask color RGB + enabled (4),
/// clip polygon start and vertex count in the clip data (2; count 0 = the
/// whole image, ADR-0047).
pub const FLOATS_PER_OBJECT: usize = 20;

/// Appends `o`'s clip polygon (image coordinates, two floats per vertex)
/// to `clips`; returns its start vertex and vertex count (0 = no clip).
fn clip_range(o: &PlacedObject, clips: &mut Vec<f32>) -> [f32; 2] {
    let Some(clip) = o.clip.as_ref().filter(|c| c.len() >= 3) else {
        return [0.0, 0.0];
    };
    let start = clips.len() / 2;
    for p in clip {
        clips.extend_from_slice(&[p.x as f32, p.y as f32]);
    }
    [start as f32, clip.len() as f32]
}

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

/// How strongly objects that go to VTTs as hidden tiles are drawn.
pub const HIDDEN_TILE_ALPHA: f32 = 0.45;

/// Instances of the objects on `layer` (none if it is hidden), in draw
/// order; their clip polygons are appended to `clips`.
pub fn object_instances(
    scene: &Scene,
    layer: &Layer,
    assets: &dyn AssetLookup,
    slot: &dyn Fn(&ContentHash) -> Option<Slot>,
    clips: &mut Vec<f32>,
) -> Vec<f32> {
    let mut out = Vec::new();
    if !layer.visible {
        return out;
    }
    let hidden_tiles = tiles::hidden(layer);
    for o in scene.objects.iter().filter(|o| o.layer == layer.id) {
        // Hidden tiles (ADR-0084) are dimmed: players don't see them yet.
        // Broken pieces stay in the image, so not those.
        let dim = if hidden_tiles && o.clip.is_none() {
            HIDDEN_TILE_ALPHA
        } else {
            1.0
        };
        let a = layer.opacity as f32 * dim;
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
                    clip_range(o, clips),
                );
            }
            None => {
                let [r, g, b] = placeholder_color(&o.asset);
                let a = 0.9 * a;
                let clip = clip_range(o, clips);
                push(
                    &mut out,
                    o,
                    assets,
                    [r * a, g * a, b * a, a],
                    None,
                    None,
                    clip,
                );
            }
        }
    }
    out
}

/// Instances of door and portal images (ADR-0066), drawn with the wall art;
/// a broken door's pieces put their clips into `clips` (ADR-0070).
pub fn art_instances(
    objects: &[PlacedObject],
    assets: &dyn AssetLookup,
    slot: &dyn Fn(&ContentHash) -> Option<Slot>,
    clips: &mut Vec<f32>,
) -> Vec<f32> {
    let mut out = Vec::new();
    for o in objects {
        match slot(&o.asset) {
            Some(s) => {
                // A door part-way open may be darkened and see-through.
                let [r, g, b, t] = o.appearance.tint.map_or([1.0; 4], unit);
                push(
                    &mut out,
                    o,
                    assets,
                    [r * t, g * t, b * t, t],
                    Some(s),
                    None,
                    clip_range(o, clips),
                );
            }
            None => {
                let [r, g, b] = placeholder_color(&o.asset);
                push(
                    &mut out,
                    o,
                    assets,
                    [r * 0.9, g * 0.9, b * 0.9, 0.9],
                    None,
                    None,
                    clip_range(o, clips),
                );
            }
        }
    }
    out
}

/// A color as four floats in 0..=1.
fn unit(c: Color) -> [f32; 4] {
    [c.r, c.g, c.b, c.a].map(|v| v as f32 / 255.0)
}

/// Thickness of drawn walls, in grid units.
const WALL_WIDTH: f64 = 0.14;
/// Side of the squares drawn at wall vertices, in grid units.
const VERTEX_SIZE: f64 = 0.22;

/// How much wider than a mark its dark casing is, in grid units.
const CASING: f64 = 0.06;

/// Length of a one-way wall's arrow, in grid units (ADR-0083).
const ARROW: f64 = 0.7;

/// `color` (straight) with alpha `alpha`, premultiplied for the GPU.
fn premultiplied(color: Color, alpha: f64) -> [f32; 4] {
    let a = (f64::from(color.a) / 255.0 * alpha) as f32;
    let c = |v: u8| v as f32 / 255.0 * a;
    [c(color.r), c(color.g), c(color.b), a]
}

/// Instance data for walls (above all objects): one quad per segment,
/// coloured by what the wall blocks (ADR-0072), and a small square per
/// vertex; a dark casing under all of them first, so they stay visible on
/// light floors.
pub fn wall_instances(scene: &Scene) -> Vec<f32> {
    let (mut casing, mut drawn) = (Vec::new(), Vec::new());
    for wall in scene.level_walls() {
        let color = marks::wall(wall.blocks);
        // A drawn wall (ADR-0042) shows its art: only a thin, faint line
        // marks its logical course.
        let (width, alpha) = if wall.style.is_some() {
            (WALL_WIDTH * 0.35, 0.55)
        } else {
            (WALL_WIDTH, 1.0)
        };
        for (a, z) in wall.segments() {
            let (dx, dy) = (z.x - a.x, z.y - a.y);
            let (center, len, turn) = (
                [(a.x + z.x) / 2.0, (a.y + z.y) / 2.0],
                dx.hypot(dy),
                dy.atan2(dx),
            );
            push_quad(
                &mut casing,
                center,
                [(len + width + CASING) / 2.0, (width + CASING) / 2.0],
                turn,
                premultiplied(marks::CASING, alpha),
            );
            push_quad(
                &mut drawn,
                center,
                [(len + width) / 2.0, width / 2.0],
                turn,
                premultiplied(color, alpha),
            );
            // A one-way wall (ADR-0083): an arrow from its middle to the
            // side it blocks from.
            if let Some(side) = wall.one_way {
                let n = match side {
                    OneWay::Left => (dy / len, -dx / len),
                    OneWay::Right => (-dy / len, dx / len),
                };
                let tip = [center[0] + n.0 * ARROW, center[1] + n.1 * ARROW];
                let heading = n.1.atan2(n.0);
                let mut arrow = |from: [f64; 2], angle: f64, length: f64| {
                    let mid = [
                        from[0] + angle.cos() * length / 2.0,
                        from[1] + angle.sin() * length / 2.0,
                    ];
                    push_quad(
                        &mut casing,
                        mid,
                        [(length + CASING) / 2.0, (WALL_WIDTH + CASING) / 2.0],
                        angle,
                        premultiplied(marks::CASING, 1.0),
                    );
                    push_quad(
                        &mut drawn,
                        mid,
                        [length / 2.0, WALL_WIDTH / 2.0],
                        angle,
                        premultiplied(color, 1.0),
                    );
                };
                arrow(center, heading, ARROW);
                let back = heading + PI;
                arrow(tip, back + 0.6, ARROW * 0.45);
                arrow(tip, back - 0.6, ARROW * 0.45);
            }
        }
        let corner = Color {
            r: (f64::from(color.r) * 0.6) as u8,
            g: (f64::from(color.g) * 0.6) as u8,
            b: (f64::from(color.b) * 0.6) as u8,
            a: 255,
        };
        for v in &wall.points {
            push_quad(
                &mut casing,
                [v.x, v.y],
                [(VERTEX_SIZE + CASING) / 2.0; 2],
                0.0,
                premultiplied(marks::CASING, 1.0),
            );
            push_quad(
                &mut drawn,
                [v.x, v.y],
                [VERTEX_SIZE / 2.0; 2],
                0.0,
                premultiplied(corner, 1.0),
            );
        }
    }
    casing.extend(drawn);
    casing
}

/// Thickness of drawn doors, in grid units (thicker than walls).
const DOOR_WIDTH: f64 = 0.28;

/// Instance data for doors and windows (above walls): one quad per door
/// on a dark casing, coloured by kind (ADR-0072); open or broken doors are
/// faded, locked or jammed ones tinted red.
pub fn door_instances(scene: &Scene) -> Vec<f32> {
    let (mut casing, mut drawn) = (Vec::new(), Vec::new());
    for door in scene.level_doors() {
        let Some((a, z)) = scene.wall(door.wall).and_then(|w| door.endpoints(w)) else {
            continue;
        };
        let mut color = marks::door(door.kind);
        if matches!(door.state, DoorState::Locked | DoorState::Jammed) {
            color = marks::locked(color);
        }
        let alpha = if door.state.is_open() {
            marks::OPEN_ALPHA
        } else {
            1.0
        };
        let (dx, dy) = (z.x - a.x, z.y - a.y);
        let (center, len, turn) = (
            [(a.x + z.x) / 2.0, (a.y + z.y) / 2.0],
            dx.hypot(dy),
            dy.atan2(dx),
        );
        push_quad(
            &mut casing,
            center,
            [(len + CASING) / 2.0, (DOOR_WIDTH + CASING) / 2.0],
            turn,
            premultiplied(marks::CASING, alpha),
        );
        push_quad(
            &mut drawn,
            center,
            [len / 2.0, DOOR_WIDTH / 2.0],
            turn,
            premultiplied(color, alpha),
        );
    }
    casing.extend(drawn);
    casing
}

/// Side of the marker drawn at each light, in grid units.
const LIGHT_MARKER: f64 = 0.4;

/// Length and thickness of the pointer showing where a beam points.
const LIGHT_POINTER: (f64, f64) = (0.7, 0.08);

/// A small marker in the light's color at each light (dimmed when off),
/// with a pointer in its beam's direction for a directional light.
pub fn light_markers(scene: &Scene) -> Vec<f32> {
    let mut out = Vec::new();
    for light in scene.level_lights() {
        let c = light.color;
        let k = if light.on { 1.0 } else { 0.35 };
        let color = [
            c.r as f32 / 255.0 * k,
            c.g as f32 / 255.0 * k,
            c.b as f32 / 255.0 * k,
            k,
        ];
        let p = light.position;
        push_quad(
            &mut out,
            [p.x, p.y],
            [LIGHT_MARKER / 2.0; 2],
            std::f64::consts::FRAC_PI_4,
            color,
        );
        if light.directional() {
            let heading = light.heading();
            let half = LIGHT_POINTER.0 / 2.0;
            push_quad(
                &mut out,
                [p.x + heading.cos() * half, p.y + heading.sin() * half],
                [half, LIGHT_POINTER.1 / 2.0],
                heading,
                color,
            );
        }
    }
    out
}

/// An untextured quad (placeholder style) at `center` with `half` size,
/// rotated by `radians`.
fn push_quad(out: &mut Vec<f32>, center: [f64; 2], half: [f64; 2], radians: f64, color: [f32; 4]) {
    out.extend_from_slice(&[
        center[0] as f32,
        center[1] as f32,
        half[0] as f32,
        half[1] as f32,
        radians as f32,
        color[0],
        color[1],
        color[2],
        color[3],
        0.0,
        0.0,
        1.0,
        1.0,
        -1.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
    ]);
}

/// Outline instances for the selected, visible objects.
pub fn selection_instances(
    scene: &Scene,
    assets: &dyn AssetLookup,
    selection: &[ObjectId],
    clips: &mut Vec<f32>,
) -> Vec<f32> {
    let selected: HashSet<ObjectId> = selection.iter().copied().collect();
    let mut out = Vec::with_capacity(selection.len() * FLOATS_PER_OBJECT);
    for o in scene.visible_objects().filter(|o| selected.contains(&o.id)) {
        let clip = clip_range(o, clips);
        push(&mut out, o, assets, SELECTION_COLOR, None, None, clip);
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
    clip: [f32; 2],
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
        clip[0],
        clip[1],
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
        door::{Door, DoorKind},
        geometry::{Point, Transform},
        id::{DoorId, LayerId, SceneId, WallId},
        scene::{Grid, Layer, LayerKind},
        wall::{Blocking, Wall},
    };

    use super::*;

    fn hash(n: u32) -> ContentHash {
        ContentHash::parse(&format!("sha256-{n:06x}{}", "0".repeat(58))).unwrap()
    }

    /// Every layer's instances, bottom first (the draw order).
    fn all(
        s: &Scene,
        assets: &dyn AssetLookup,
        slot: &dyn Fn(&ContentHash) -> Option<Slot>,
    ) -> Vec<f32> {
        s.layers
            .iter()
            .flat_map(|l| object_instances(s, l, assets, slot, &mut Vec::new()))
            .collect()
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
                clip: None,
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
        let data = all(&s, &Sizes, &|_| Some(slot));
        assert_eq!(&data[5..9], &[1.0, 0.0, 0.0, 1.0], "tinted red");
        assert_eq!(&data[14..18], &[0.0, 0.0, 1.0, 1.0], "colorable: mask on");
        assert_eq!(field(&data, 17), [1.0, 0.0, 0.0], "only colorable assets");
    }

    #[test]
    fn layers_in_order_then_objects_in_order() {
        assert_eq!(
            field(&all(&scene(), &NoAssets, &|_| None), 0),
            [2.0, 3.0, 1.0]
        );
    }

    #[test]
    fn hidden_layers_are_skipped_and_opacity_applies() {
        let mut s = scene();
        s.layers[1].visible = false;
        s.layers[0].opacity = 0.5;
        let data = all(&s, &NoAssets, &|_| None);
        assert_eq!(field(&data, 0), [2.0, 3.0]);
        assert!((data[8] - 0.45).abs() < 1e-6, "alpha = 0.9 * layer opacity");
    }

    #[test]
    fn hidden_tiles_are_dimmed() {
        let mut s = scene();
        s.layers[0].kind = LayerKind::Gm;
        s.layers[0].tiles = true;
        s.objects[2].clip = Some(vec![
            Point::new(0.0, 0.0),
            Point::new(1.0, 0.0),
            Point::new(0.0, 1.0),
        ]);
        let data = all(&s, &NoAssets, &|_| None);
        let alpha = |i: usize| data[i * FLOATS_PER_OBJECT + 8];
        assert!(
            (alpha(0) - 0.9 * HIDDEN_TILE_ALPHA).abs() < 1e-6,
            "a hidden tile"
        );
        assert!(
            (alpha(1) - 0.9).abs() < 1e-6,
            "a broken piece stays in the image"
        );
        s.layers[0].tiles = false;
        let data = all(&s, &NoAssets, &|_| None);
        assert!((data[8] - 0.9).abs() < 1e-6, "baked: drawn as it is");
    }

    #[test]
    fn textured_objects_use_their_slot_and_real_size() {
        let slot = Slot {
            uv_min: [0.1, 0.2],
            uv_max: [0.3, 0.4],
            layer: 2.0,
        };
        let textured = hash(2 * 0x30_0000);
        let data = all(&scene(), &Sizes, &|h| (*h == textured).then_some(slot));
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
        let data = all(&s, &NoAssets, &|_| Some(slot));
        assert_eq!((data[9], data[11]), (0.3, 0.1));
    }

    #[test]
    fn pieces_name_their_clip_polygon() {
        let mut s = scene();
        let triangle = vec![
            Point::new(0.0, 0.0),
            Point::new(1.0, 0.0),
            Point::new(0.0, 1.0),
        ];
        s.objects[1].clip = Some(triangle);
        let mut clips = Vec::new();
        let data: Vec<f32> = s
            .layers
            .iter()
            .flat_map(|l| object_instances(&s, l, &NoAssets, &|_| None, &mut clips))
            .collect();
        assert_eq!(field(&data, 18), [0.0, 0.0, 0.0], "start");
        let mut counts = field(&data, 19);
        counts.sort_by(f32::total_cmp);
        assert_eq!(counts, [0.0, 0.0, 3.0], "only the piece has a clip");
        assert_eq!(clips, [0.0, 0.0, 1.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn selection_outlines_only_visible_selected_objects() {
        let mut s = scene();
        assert_eq!(
            field(
                &selection_instances(&s, &NoAssets, &[ObjectId(3), ObjectId(1)], &mut Vec::new()),
                0
            ),
            [3.0, 1.0]
        );
        s.layers[1].visible = false;
        assert_eq!(
            field(
                &selection_instances(&s, &NoAssets, &[ObjectId(3), ObjectId(1)], &mut Vec::new()),
                0
            ),
            [3.0]
        );
    }

    #[test]
    fn walls_become_segments_and_vertices() {
        let mut s = scene();
        s.walls.push(Wall {
            id: WallId(1),
            points: vec![
                Point::new(0.0, 0.0),
                Point::new(4.0, 0.0),
                Point::new(4.0, 3.0),
            ],
            blocks: Blocking::WALL,
            levels: Vec::new(),
            style: None,
            thickness: None,
            shadow: false,
            one_way: None,
            proximity: None,
            opaque: Default::default(),
        });
        let data = wall_instances(&s);
        assert_eq!(
            data.len(),
            2 * (2 + 3) * FLOATS_PER_OBJECT,
            "2 segments, 3 vertices, each on a casing"
        );
        // The casings first, then the marks over them.
        let mark = &data[5 * FLOATS_PER_OBJECT..];
        assert_eq!((mark[0], mark[1]), (2.0, 0.0), "segment center");
        assert!(
            (mark[2] - 2.07).abs() < 1e-6,
            "half length incl. joint overlap"
        );
        assert!(data[3] > mark[3], "the casing is wider");
        assert_eq!(mark[13], -1.0, "untextured");
    }

    #[test]
    fn doors_sit_on_their_wall_segment() {
        let mut s = scene();
        s.walls.push(Wall {
            id: WallId(1),
            points: vec![
                Point::new(0.0, 0.0),
                Point::new(4.0, 0.0),
                Point::new(4.0, 4.0),
            ],
            blocks: Blocking::WALL,
            levels: Vec::new(),
            style: None,
            thickness: None,
            shadow: false,
            one_way: None,
            proximity: None,
            opaque: Default::default(),
        });
        let door = |id, state| Door {
            id: DoorId(id),
            wall: WallId(1),
            segment: 1,
            span: (0.25, 0.75),
            kind: DoorKind::Door,
            state,
            art: None,
            animation: Default::default(),
            sound: None,
            opaque: Default::default(),
        };
        s.doors.push(door(1, DoorState::Closed));
        s.doors.push(door(2, DoorState::Open));
        let data = door_instances(&s);
        assert_eq!(data.len(), 4 * FLOATS_PER_OBJECT, "two doors on casings");
        let mark = &data[2 * FLOATS_PER_OBJECT..];
        assert_eq!(
            (mark[0], mark[1], mark[2]),
            (4.0, 2.0, 1.0),
            "center, half length"
        );
        assert!(
            (mark[FLOATS_PER_OBJECT + 8] - 0.45).abs() < 1e-6,
            "open doors are translucent"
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
