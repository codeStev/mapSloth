//! Tests of the CPU bake.

use std::sync::atomic::{AtomicUsize, Ordering};

use mapsloth_domain::{
    fluid::Fluid,
    geometry::Transform,
    id::{FillId, FluidId, LayerId, ObjectId, PaintId, PathId, SceneId, WallId},
    opaque::Opaque,
    scene::{Grid, GridKind, Layer, LayerKind},
    terrain::Paint,
};

use super::*;
use crate::ports::AssetError;
use crate::progress::unwatched;

fn hash(n: u8) -> ContentHash {
    ContentHash::parse(&format!("sha256-{}", format!("{n:02x}").repeat(32))).unwrap()
}

/// Asset 1: a 2 × 2 px image, red on the left, blue on the right.
/// Asset 2: a pure-red (mask) pixel. Everything is 1 × 1 cell.
struct Fake {
    decodes: AtomicUsize,
}

impl AssetImages for Fake {
    fn decode(&self, h: &ContentHash, _: u32) -> Result<DecodedImage, AssetError> {
        self.decodes.fetch_add(1, Ordering::Relaxed);
        if *h == hash(1) {
            let (r, b) = ([255, 0, 0, 255], [0, 0, 255, 255]);
            Ok(DecodedImage {
                width: 2,
                height: 2,
                rgba: [r, b, r, b].concat(),
            })
        } else if *h == hash(2) {
            Ok(DecodedImage {
                width: 1,
                height: 1,
                rgba: vec![128, 0, 0, 255],
            })
        } else if *h == hash(3) {
            // An object-like texture: green, see-through, green.
            let (g, clear) = ([0, 255, 0, 255], [0, 0, 0, 0]);
            Ok(DecodedImage {
                width: 3,
                height: 1,
                rgba: [g, clear, g].concat(),
            })
        } else {
            Err(AssetError::UnknownAsset(h.clone()))
        }
    }
}

impl AssetLookup for Fake {
    fn base_size(&self, _: &ContentHash) -> Point {
        Point::new(1.0, 1.0)
    }
    fn texture(&self, _: &ContentHash) -> Option<Arc<DecodedImage>> {
        None
    }
    fn colorable(&self, h: &ContentHash) -> bool {
        *h == hash(2)
    }
}

fn scene() -> Scene {
    Scene::new(
        SceneId(1),
        "t",
        Grid::default(),
        Point::new(4.0, 2.0),
        vec![
            Layer::new(LayerId(1), "Floor", LayerKind::Raster),
            Layer::new(LayerId(2), "Objects", LayerKind::Objects),
        ],
    )
}

fn object(id: u128, asset: u8, x: f64, y: f64) -> PlacedObject {
    PlacedObject {
        id: ObjectId(id),
        layer: LayerId(2),
        asset: hash(asset),
        transform: Transform::at(Point::new(x, y)),
        appearance: Default::default(),
        clip: None,
        opaque: Opaque::default(),
    }
}

fn pixel(b: &Baked, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * b.image.width + x) * 4) as usize;
    b.image.rgba[i..i + 4].try_into().unwrap()
}

fn fake() -> Fake {
    Fake {
        decodes: AtomicUsize::new(0),
    }
}

#[test]
fn every_level_is_baked_with_its_own_art() {
    let f = fake();
    let mut s = scene();
    s.objects.push(object(1, 1, 0.5, 0.5));
    let upper = Level {
        info: LevelInfo {
            id: LevelId(7),
            name: "Upper".into(),
            elevation: 10.0,
            height: 10.0,
        },
        layers: s.layers.clone(),
        objects: Vec::new(),
        fills: Vec::new(),
        terrain: None,
        paints: Vec::new(),
        fluids: Vec::new(),
        paths: Vec::new(),
        opaque: Opaque::default(),
    };
    s.other_levels.push(upper);
    let bakes = bake_levels(
        &s,
        &f,
        &f,
        BakeOptions {
            pixels_per_cell: 10,
        },
        &mut unwatched,
    )
    .unwrap();
    let names: Vec<&str> = bakes.iter().map(|b| b.info.name.as_str()).collect();
    assert_eq!(names, ["Ground floor", "Upper"]);
    assert!(
        pixel(&bakes[0].baked, 1, 5)[0] > 200,
        "the object is on the ground floor"
    );
    assert_eq!(pixel(&bakes[1].baked, 1, 5), BACKGROUND, "not upstairs");
}

#[test]
fn upper_levels_see_the_levels_below_but_not_the_cellar() {
    let f = fake();
    let mut s = scene();
    s.objects.push(object(1, 1, 0.5, 0.5));
    let level = |id, elevation| Level {
        info: LevelInfo {
            id: LevelId(id),
            name: format!("L{id}"),
            elevation,
            height: 10.0,
        },
        layers: s.layers.clone(),
        objects: Vec::new(),
        fills: Vec::new(),
        terrain: None,
        paints: Vec::new(),
        fluids: Vec::new(),
        paths: Vec::new(),
        opaque: Opaque::default(),
    };
    let (cellar, upper) = (level(5, -10.0), level(7, 10.0));
    s.other_levels = vec![cellar, upper];
    s.level_index = 1;
    let options = BakeOptions {
        pixels_per_cell: 10,
    };
    assert!(levels_below(&s).is_empty(), "the ground sees nothing below");
    assert!(bake_below(&s, &f, &f, options).unwrap().is_none());

    SwitchLevelCommand { to: LevelId(7) }.apply(&mut s).unwrap();
    assert_eq!(levels_below(&s), [LevelId(0)], "not the cellar");
    let key = below_key(&s);
    assert!(key.is_some());
    let below = bake_below(&s, &f, &f, options).unwrap().unwrap();
    assert!(pixel(&below, 1, 5)[0] > 200, "the ground's object shows");
    assert_eq!(pixel(&below, 35, 15), BACKGROUND, "opaque elsewhere");

    // Edits upstairs don't change what's below.
    s.objects.push(object(2, 1, 3.5, 3.5));
    s.walls.push(Wall {
        id: WallId(9),
        points: vec![Point::new(0.0, 0.0), Point::new(2.0, 0.0)],
        blocks: Default::default(),
        levels: vec![LevelId(7)],
        style: None,
        thickness: None,
        shadow: false,
        one_way: None,
        proximity: None,
        opaque: Opaque::default(),
    });
    assert_eq!(below_key(&s), key);
}

#[test]
fn drawn_shapes_trace_what_is_drawn_with_holes() {
    // 4 × 2 cells at 10 px: a 3 × 1 cell block and a one-pixel speck.
    let ppc = 10u32;
    let (w, h) = (40u32, 20u32);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    let mut set = |x: u32, y: u32| rgba[((y * w + x) * 4 + 3) as usize] = 255;
    for y in 0..10 {
        for x in 0..30 {
            set(x, y);
        }
    }
    set(35, 15);
    let baked = Baked {
        image: DecodedImage {
            width: w,
            height: h,
            rgba,
        },
        pixels_per_cell: ppc,
        missing: Vec::new(),
    };
    let shapes = drawn_shapes(&baked, Point::new(4.0, 2.0));
    assert_eq!(shapes.len(), 1, "the speck is left out");
    let (outline, holes) = &shapes[0];
    assert!(holes.is_empty());
    let (min_x, max_x) = outline
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.x), b.max(p.x)));
    assert!(min_x < 0.2 && (max_x - 3.0).abs() < 0.3, "{min_x}..{max_x}");
}

#[test]
fn size_follows_the_resolution_and_is_limited() {
    let f = fake();
    let b = bake(
        &scene(),
        &f,
        &f,
        BakeOptions {
            pixels_per_cell: 10,
        },
    )
    .unwrap();
    assert_eq!((b.image.width, b.image.height), (40, 20));
    assert_eq!(pixel(&b, 0, 0), BACKGROUND);
    let mut huge = scene();
    huge.size = Point::new(1000.0, 10.0);
    assert!(matches!(
        bake(
            &huge,
            &f,
            &f,
            BakeOptions {
                pixels_per_cell: 100
            }
        ),
        Err(BakeError::TooLarge { .. })
    ));
}

#[test]
fn objects_are_drawn_rotated_and_mirrored() {
    let f = fake();
    let mut s = scene();
    s.objects.push(object(1, 1, 0.5, 0.5));
    let mut turned = object(2, 1, 1.5, 0.5);
    turned.transform.rotation = 180.0;
    s.objects.push(turned);
    let mut mirrored = object(3, 1, 2.5, 0.5);
    mirrored.transform.mirror = true;
    s.objects.push(mirrored);
    let b = bake(
        &s,
        &f,
        &f,
        BakeOptions {
            pixels_per_cell: 10,
        },
    )
    .unwrap();
    let red_left = pixel(&b, 1, 5);
    assert!(red_left[0] > 200 && red_left[2] < 50, "{red_left:?}");
    let turned_left = pixel(&b, 11, 5);
    assert!(turned_left[2] > 200, "rotated 180°: blue on the left");
    let mirrored_left = pixel(&b, 21, 5);
    assert!(mirrored_left[2] > 200, "mirrored: blue on the left");
    assert_eq!(pixel(&b, 35, 15), BACKGROUND);
}

#[test]
fn a_clipped_piece_draws_only_its_part() {
    let f = fake();
    let mut s = scene();
    // The image's left (red) half, also when mirrored (then on the right).
    let left_half = vec![
        Point::new(0.0, 0.0),
        Point::new(0.5, 0.0),
        Point::new(0.5, 1.0),
        Point::new(0.0, 1.0),
    ];
    let mut piece = object(1, 1, 0.5, 0.5);
    piece.clip = Some(left_half.clone());
    s.objects.push(piece);
    let mut mirrored = object(2, 1, 1.5, 0.5);
    mirrored.transform.mirror = true;
    mirrored.clip = Some(left_half);
    s.objects.push(mirrored);
    let b = bake(
        &s,
        &f,
        &f,
        BakeOptions {
            pixels_per_cell: 10,
        },
    )
    .unwrap();
    assert!(pixel(&b, 2, 5)[0] > 200, "the red half is drawn");
    assert_eq!(pixel(&b, 8, 5), BACKGROUND, "the blue half isn't");
    assert_eq!(
        pixel(&b, 12, 5),
        BACKGROUND,
        "mirrored: left is the blue half"
    );
    assert!(pixel(&b, 18, 5)[0] > 200, "mirrored: red on the right");
}

#[test]
fn transparent_bakes_leave_empty_space_clear() {
    let f = fake();
    let mut s = scene();
    s.objects.push(object(1, 2, 0.5, 0.5));
    let b = bake_transparent(&s, &f, &f, BakeOptions { pixels_per_cell: 4 }).unwrap();
    assert_eq!(pixel(&b, 2, 2)[3], 255, "the object is opaque");
    assert_eq!(pixel(&b, 14, 6), [0, 0, 0, 0], "nothing else is drawn");
}

#[test]
fn masks_are_recolored_and_missing_assets_reported() {
    let f = fake();
    let mut s = scene();
    let mut colored = object(1, 2, 0.5, 0.5);
    colored.appearance.mask_color = Color::from_hex("#00ff00");
    s.objects.push(colored);
    s.objects.push(object(2, 9, 2.5, 0.5));
    s.objects.push(object(3, 9, 3.5, 0.5));
    let b = bake(&s, &f, &f, BakeOptions { pixels_per_cell: 4 }).unwrap();
    let p = pixel(&b, 2, 2);
    assert_eq!((p[0], p[2]), (0, 0));
    assert!(
        (120..=136).contains(&p[1]),
        "green with the red's shading: {p:?}"
    );
    assert_eq!(b.missing, [hash(9)], "reported once");
    assert_eq!(
        f.decodes.load(Ordering::Relaxed),
        2,
        "each asset decoded once"
    );
}

#[test]
fn terrain_blends_its_slots_by_weight() {
    let f = fake();
    let mut s = scene();
    let mut t = Terrain::with_slots(s.size, 2);
    t.slots[0] = Some(hash(1));
    t.slots[1] = Some(hash(2));
    // Slot 1 (the dark red pixel) on the right half.
    for y in 0..t.height {
        for x in t.width / 2 + 1..t.width {
            let i = t.index(x, y);
            t.sample_mut(i).copy_from_slice(&[0, 255]);
        }
    }
    s.terrain = Some(t);
    let b = bake(
        &s,
        &f,
        &f,
        BakeOptions {
            pixels_per_cell: 10,
        },
    )
    .unwrap();
    assert!(pixel(&b, 1, 5)[0] > 200, "slot 0 texture on the left");
    let right = pixel(&b, 35, 5);
    assert!(
        (120..=136).contains(&right[0]) && right[2] < 10,
        "slot 1 on the right: {right:?}"
    );
}

#[test]
fn walls_with_a_style_are_drawn_above_objects_with_their_door_gaps() {
    use mapsloth_domain::{
        door::{Door, DoorKind, DoorState},
        id::{DoorId, WallId},
        wall::{Blocking, Wall},
    };
    let f = fake();
    let mut s = scene();
    // A 2 × 2 px red-and-blue object right under the wall.
    s.objects.push(object(1, 2, 0.5, 1.0));
    s.walls.push(Wall {
        id: WallId(1),
        points: vec![Point::new(0.0, 1.0), Point::new(4.0, 1.0)],
        blocks: Blocking::WALL,
        levels: Vec::new(),
        style: Some(hash(1)),
        thickness: None,
        shadow: false,
        one_way: None,
        proximity: None,
        opaque: Opaque::default(),
    });
    s.doors.push(Door {
        id: DoorId(1),
        wall: WallId(1),
        segment: 0,
        span: (0.5, 0.75),
        kind: DoorKind::Door,
        state: DoorState::Closed,
        art: None,
        animation: Default::default(),
        sound: None,
        opaque: Opaque::default(),
    });
    let b = bake(
        &s,
        &f,
        &f,
        BakeOptions {
            pixels_per_cell: 10,
        },
    )
    .unwrap();
    // The object has no blue; the wall texture does.
    let on_wall = pixel(&b, 5, 10);
    assert!(on_wall[2] > 50, "the wall covers the object: {on_wall:?}");
    assert_eq!(pixel(&b, 25, 10), BACKGROUND, "the door gap stays open");
    assert_ne!(pixel(&b, 35, 10), BACKGROUND, "wall again after the door");
    assert_eq!(pixel(&b, 25, 2), BACKGROUND, "nothing beside the wall");
    // A shadow falls beside it, darkest at the wall (ADR-0133).
    s.walls[0].shadow = true;
    let options = BakeOptions {
        pixels_per_cell: 10,
    };
    let shaded = bake(&s, &f, &f, options).unwrap();
    assert_eq!(pixel(&shaded, 5, 10), on_wall, "not on the wall");
    let [near, far] = [16, 17].map(|y| pixel(&shaded, 5, y)[1]);
    assert!(near < far && far < BACKGROUND[1], "{near} {far}");
    s.walls[0].shadow = false;
    // With an image, the door fills its gap (ADR-0066).
    s.doors[0].art = Some(hash(2));
    let b = bake(
        &s,
        &f,
        &f,
        BakeOptions {
            pixels_per_cell: 10,
        },
    )
    .unwrap();
    assert_eq!(pixel(&b, 25, 10), [128, 0, 0, 255], "the door's image");
    assert_eq!(
        pixel(&b, 25, 2),
        BACKGROUND,
        "as high as the image (1 cell)"
    );
}

#[test]
fn layers_are_drawn_in_order_with_fills_on_any_layer() {
    use mapsloth_domain::{fill::Fill, id::FillId};
    let f = fake();
    let mut s = scene();
    s.layers
        .push(Layer::new(LayerId(3), "Roofs", LayerKind::Overhead));
    // A mask-red object below, a red-and-blue roof fill above it.
    s.objects.push(object(1, 2, 1.0, 1.0));
    s.fills.push(Fill {
        id: FillId(1),
        layer: LayerId(3),
        polygon: vec![
            Point::new(0.0, 0.0),
            Point::new(2.0, 0.0),
            Point::new(2.0, 2.0),
            Point::new(0.0, 2.0),
        ],
        texture: hash(1),
        scale: 1.0,
        rotation: 0.0,
        shade: 0.0,
        tint: None,
        opaque: Opaque::default(),
    });
    let b = bake(
        &s,
        &f,
        &f,
        BakeOptions {
            pixels_per_cell: 10,
        },
    )
    .unwrap();
    let p = pixel(&b, 12, 10);
    assert!(
        p[2] > 200 || p[0] > 200,
        "the roof covers the object: {p:?}"
    );
    assert_ne!(p, [128, 0, 0, 255]);
    s.layers[2].visible = false;
    let b = bake(
        &s,
        &f,
        &f,
        BakeOptions {
            pixels_per_cell: 10,
        },
    )
    .unwrap();
    assert_eq!(pixel(&b, 12, 10)[2], 0, "hidden roofs show the object");
}

#[test]
fn split_bakes_put_overhead_art_into_a_transparent_foreground() {
    let f = fake();
    let mut s = scene();
    s.layers
        .push(Layer::new(LayerId(3), "Overhead", LayerKind::Overhead));
    s.objects.push(object(1, 2, 0.5, 0.5));
    let mut roof = object(2, 2, 2.5, 0.5);
    roof.layer = LayerId(3);
    s.objects.push(roof);
    let options = BakeOptions {
        pixels_per_cell: 10,
    };
    let levels = bake_levels_split(&s, &f, &f, options, &mut unwatched).unwrap();
    assert_eq!(
        foregrounds(&s),
        foregrounds_of(&levels),
        "known before baking"
    );
    let (back, front) = (&levels[0].baked, levels[0].foreground.as_ref().unwrap());
    assert_ne!(
        pixel(back, 5, 5),
        BACKGROUND,
        "the object is in the background"
    );
    assert_eq!(pixel(back, 25, 5), BACKGROUND, "the roof is not");
    assert_eq!(pixel(front, 25, 5)[3], 255, "the roof is in the foreground");
    assert_eq!(pixel(front, 5, 5)[3], 0, "transparent elsewhere");
    // A level above another is transparent where nothing is drawn; the
    // lowest one (the base) is opaque.
    s.level.elevation = 10.0;
    s.objects.pop();
    s.other_levels.push(Level {
        info: LevelInfo {
            id: LevelId(7),
            name: "Ground".into(),
            elevation: 0.0,
            height: 10.0,
        },
        layers: s.layers.clone(),
        objects: Vec::new(),
        fills: Vec::new(),
        terrain: None,
        paints: Vec::new(),
        fluids: Vec::new(),
        paths: Vec::new(),
        opaque: Opaque::default(),
    });
    s.level_index = 1;
    let levels = bake_levels_split(&s, &f, &f, options, &mut unwatched).unwrap();
    assert_eq!(pixel(&levels[0].baked, 35, 15), BACKGROUND, "the base");
    assert_eq!(pixel(&levels[1].baked, 35, 15)[3], 0, "the level above");
    assert!(levels[1].foreground.is_none(), "nothing overhead");
    assert_eq!(
        foregrounds(&s),
        foregrounds_of(&levels),
        "known before baking"
    );
}

/// Each level's id and whether it gets a foreground, as [`export_levels`]
/// predicts it.
fn foregrounds(scene: &Scene) -> Vec<(LevelId, bool)> {
    export_levels(scene, false)
        .into_iter()
        .map(|(info, foreground)| (info.id, foreground))
        .collect()
}

/// The same, as a split bake came out.
fn foregrounds_of(levels: &[LevelBake]) -> Vec<(LevelId, bool)> {
    levels
        .iter()
        .map(|l| (l.info.id, l.foreground.is_some()))
        .collect()
}

#[test]
fn paths_follow_their_line_with_soft_edges() {
    let f = fake();
    let mut s = scene();
    s.paths.push(Path {
        id: PathId(1),
        layer: None,
        points: vec![Point::new(0.0, 1.0), Point::new(4.0, 1.0)],
        width: 1.0,
        texture: hash(1),
        closed: false,
        smooth: false,
        fade: 0.5,
        opaque: Opaque::default(),
    });
    let b = bake(
        &s,
        &f,
        &f,
        BakeOptions {
            pixels_per_cell: 10,
        },
    )
    .unwrap();
    let middle = pixel(&b, 2, 10);
    assert!(
        middle[0] > 200,
        "left half of the texture is red: {middle:?}"
    );
    assert_eq!(pixel(&b, 2, 2), BACKGROUND, "outside the path");
    let edge = pixel(&b, 2, 14);
    assert!(edge[0] < middle[0], "faded edge: {edge:?}");
}

#[test]
fn liquids_are_baked_inside_their_outline() {
    let f = fake();
    let mut s = scene();
    s.fluids.push(Fluid {
        id: FluidId(1),
        layer: None,
        kind: FluidKind::Water,
        polygon: vec![
            Point::new(0.0, 0.0),
            Point::new(2.0, 0.0),
            Point::new(2.0, 2.0),
            Point::new(0.0, 2.0),
        ],
        holes: Vec::new(),
        depth: 1.0,
        flow: None,
        gameplay: Vec::new(),
        opaque: Opaque::default(),
    });
    let b = bake(
        &s,
        &f,
        &f,
        BakeOptions {
            pixels_per_cell: 10,
        },
    )
    .unwrap();
    let inside = pixel(&b, 10, 10);
    assert!(inside[2] > inside[0] + 40, "blue water: {inside:?}");
    assert_eq!(pixel(&b, 35, 10), BACKGROUND, "dry land untouched");
}

/// The pixel in the middle of a map with a path and water on `layers`, an
/// object (green) on Objects and a floor there.
fn middle_with(change: impl FnOnce(&mut Scene)) -> [u8; 4] {
    let f = fake();
    let mut s = scene();
    s.paths.push(Path {
        id: PathId(1),
        layer: None,
        points: vec![Point::new(0.0, 1.0), Point::new(4.0, 1.0)],
        width: 2.0,
        texture: hash(1),
        closed: false,
        smooth: false,
        fade: 0.01,
        opaque: Opaque::default(),
    });
    change(&mut s);
    let options = BakeOptions {
        pixels_per_cell: 10,
    };
    pixel(&bake(&s, &f, &f, options).unwrap(), 12, 10)
}

#[test]
fn paths_and_liquids_lie_on_their_layer() {
    let square = vec![
        Point::new(0.0, 0.0),
        Point::new(4.0, 0.0),
        Point::new(4.0, 2.0),
        Point::new(0.0, 2.0),
    ];
    let floor = |s: &mut Scene, layer| {
        s.fills.push(Fill {
            id: FillId(1),
            layer: LayerId(layer),
            polygon: square.clone(),
            texture: hash(2),
            scale: 1.0,
            rotation: 0.0,
            shade: 0.0,
            tint: None,
            opaque: Opaque::default(),
        });
    };
    let path = middle_with(|_| {});
    let under = middle_with(|s| floor(s, 2));
    assert_ne!(under, path, "a floor on Objects covers the ground's path");
    let over = middle_with(|s| {
        floor(s, 2);
        s.paths[0].layer = Some(LayerId(2));
    });
    assert_eq!(over, path, "on Objects it lies above the floor there");
    let below = middle_with(|s| {
        floor(s, 1);
        s.paths[0].layer = Some(LayerId(1));
        s.layers.swap(0, 1);
    });
    assert_eq!(below, path, "the layer's order counts");
    let hidden = middle_with(|s| {
        s.paths[0].layer = Some(LayerId(2));
        s.layers[1].visible = false;
    });
    assert_eq!(hidden, BACKGROUND, "hidden with its layer");
    let faded = middle_with(|s| {
        s.paths[0].layer = Some(LayerId(2));
        s.layers[1].opacity = 0.5;
    });
    assert!(
        faded[0] < path[0] && faded[0] > BACKGROUND[0],
        "at the layer's opacity: {faded:?}"
    );
    let water = |layer| Fluid {
        id: FluidId(1),
        layer,
        kind: FluidKind::Water,
        polygon: square.clone(),
        holes: Vec::new(),
        depth: 1.0,
        flow: None,
        gameplay: Vec::new(),
        opaque: Opaque::default(),
    };
    let flooded = middle_with(|s| s.fluids.push(water(None)));
    assert!(flooded[2] > flooded[0], "water over the path: {flooded:?}");
    let dry = middle_with(|s| {
        s.fluids.push(water(None));
        s.paths[0].layer = Some(LayerId(2));
    });
    assert_eq!(dry, path, "a path above the ground's water: a bridge");
    let pool = middle_with(|s| {
        floor(s, 2);
        s.fluids.push(water(Some(LayerId(2))));
    });
    assert!(pool[2] > pool[0] + 40, "a pool on a floor: {pool:?}");
}

#[test]
fn the_base_slot_shows_through_a_see_through_slot() {
    let f = fake();
    let mut s = scene();
    let mut t = Terrain::with_slots(s.size, 2);
    t.slots[0] = Some(hash(2));
    t.slots[1] = Some(hash(3));
    for i in 0..(t.width * t.height) as usize {
        t.sample_mut(i).copy_from_slice(&[0, 255]);
    }
    s.terrain = Some(t);
    let b = bake(
        &s,
        &f,
        &f,
        BakeOptions {
            pixels_per_cell: 30,
        },
    )
    .unwrap();
    assert!(pixel(&b, 2, 15)[1] > 200, "the painted slot (green)");
    let gap = pixel(&b, 15, 15);
    assert!(
        gap[0] > 100 && gap[1] < 50,
        "the base (dark red) in its gap: {gap:?}"
    );
}

#[test]
fn a_colour_slot_paints_its_colour() {
    let f = fake();
    let mut s = scene();
    let mut t = Terrain::with_slots(s.size, 2);
    t.slots[0] = Some(hash(2));
    t.colors[1] = Some(Color::rgb(0, 0, 255));
    // The first cell (and a bit) in the colour.
    for y in 0..=5 {
        for x in 0..=5 {
            let i = t.index(x, y);
            t.sample_mut(i).copy_from_slice(&[0, 255]);
        }
    }
    s.terrain = Some(t);
    let b = bake(&s, &f, &f, BakeOptions { pixels_per_cell: 4 }).unwrap();
    let p = pixel(&b, 1, 1);
    assert!(
        p[2] > 200 && p[0] < 50,
        "blue where the colour slot is: {p:?}"
    );
    assert!(pixel(&b, 12, 6)[0] > 100, "the base elsewhere");
}

#[test]
fn tinted_red_mask_textures_take_the_tint() {
    let f = fake();
    let mut s = scene();
    // Asset 1 is red on the left: a red mask, as colorable patterns are.
    s.fills.push(Fill {
        id: FillId(1),
        layer: LayerId(1),
        polygon: vec![
            Point::new(0.0, 0.0),
            Point::new(2.0, 0.0),
            Point::new(2.0, 2.0),
            Point::new(0.0, 2.0),
        ],
        texture: hash(1),
        scale: 1.0,
        rotation: 0.0,
        shade: 0.0,
        tint: Some(Color::rgb(0, 0, 255)),
        opaque: Opaque::default(),
    });
    let b = bake(
        &s,
        &f,
        &f,
        BakeOptions {
            pixels_per_cell: 10,
        },
    )
    .unwrap();
    let p = pixel(&b, 2, 5);
    assert!(p[2] > 200 && p[0] < 50, "blue, not black: {p:?}");
}

#[test]
fn tinted_red_objects_take_the_tint_like_fills() {
    let f = fake();
    let mut s = scene();
    // Asset 1 is red on the left, like a colorable pattern placed as an object.
    let mut o = object(1, 1, 1.0, 1.0);
    o.transform.scale = Point::new(2.0, 2.0);
    o.appearance.tint = Some(Color::rgb(0, 0, 255));
    s.objects.push(o);
    let b = bake(
        &s,
        &f,
        &f,
        BakeOptions {
            pixels_per_cell: 10,
        },
    )
    .unwrap();
    let p = pixel(&b, 2, 5);
    assert!(p[2] > 200 && p[0] < 50, "blue, not red times blue: {p:?}");
}

#[test]
fn fills_tile_their_texture_inside_the_polygon() {
    let f = fake();
    let mut s = scene();
    s.fills.push(Fill {
        id: FillId(1),
        layer: LayerId(1),
        polygon: vec![
            Point::new(0.0, 0.0),
            Point::new(2.0, 0.0),
            Point::new(2.0, 2.0),
            Point::new(0.0, 2.0),
        ],
        texture: hash(1),
        scale: 1.0,
        rotation: 0.0,
        shade: 0.0,
        tint: None,
        opaque: Opaque::default(),
    });
    let b = bake(
        &s,
        &f,
        &f,
        BakeOptions {
            pixels_per_cell: 10,
        },
    )
    .unwrap();
    assert!(pixel(&b, 1, 5)[0] > 200, "first tile, left half red");
    assert!(pixel(&b, 11, 5)[0] > 200, "second tile repeats");
    assert!(pixel(&b, 8, 5)[2] > 200, "right half blue");
    assert_eq!(pixel(&b, 25, 5), BACKGROUND, "outside the polygon");
    // A quarter turn clockwise: the red left half is on top now; the shade
    // darkens it and keeps its colour (ADR-0124).
    s.fills[0].rotation = 90.0;
    s.fills[0].shade = 0.5;
    let options = BakeOptions {
        pixels_per_cell: 10,
    };
    let b = bake(&s, &f, &f, options).unwrap();
    let (top, bottom) = (pixel(&b, 5, 2), pixel(&b, 5, 7));
    assert!((110..=145).contains(&top[0]) && top[2] < 40, "{top:?}");
    assert!(
        (110..=145).contains(&bottom[2]) && bottom[0] < 40,
        "{bottom:?}"
    );
}

#[test]
fn a_paint_sheet_lies_over_the_object_below_it_and_under_the_one_above() {
    let f = fake();
    let mut s = scene();
    // Two dark red objects side by side on the Objects layer; a blue sheet
    // above the first one, painted over both cells.
    s.objects.push(object(1, 2, 0.5, 0.5));
    s.objects.push(object(2, 2, 1.5, 0.5));
    let mut t = Terrain::transparent(s.size);
    t.colors[0] = Some(Color::rgb(0, 0, 255));
    for y in 0..=5 {
        for x in 0..=9 {
            let i = t.index(x, y);
            t.sample_mut(i).copy_from_slice(&[255]);
        }
    }
    s.paints.push(Paint {
        id: PaintId(1),
        layer: LayerId(2),
        above: Some(ObjectId(1)),
        terrain: t,
    });
    let b = bake(&s, &f, &f, BakeOptions { pixels_per_cell: 4 }).unwrap();
    let p = pixel(&b, 1, 1);
    assert!(
        p[2] > 200 && p[0] < 50,
        "the sheet over the first object: {p:?}"
    );
    let p = pixel(&b, 5, 1);
    assert!(
        p[0] > 100 && p[2] < 50,
        "the second object over the sheet: {p:?}"
    );
    let p = pixel(&b, 14, 6);
    assert!(p[2] < 50, "unpainted stays clear: {p:?}");
}

#[test]
fn a_preview_image_takes_the_mask_colour_and_tint_like_the_bake() {
    // A half-dark red mask pixel, a blue pixel, a see-through red one.
    let image = DecodedImage {
        width: 3,
        height: 1,
        rgba: vec![128, 0, 0, 255, 0, 0, 255, 255, 255, 0, 0, 0],
    };
    let green = Appearance {
        mask_color: Some(Color::rgb(0, 200, 0)),
        tint: None,
    };
    let out = with_appearance(&image, &green);
    assert_eq!(
        &out.rgba[..4],
        &[0, 100, 0, 255],
        "mask recoloured, shading kept"
    );
    assert_eq!(&out.rgba[4..8], &[0, 0, 255, 255], "other colours stay");
    assert_eq!(out.rgba[11], 0, "transparent stays transparent");
    // A tint colours the shading only: red patterns (Dungeondraft's
    // colorable ones) take the colour instead of mixing with their red.
    let blue = Appearance {
        mask_color: None,
        tint: Some(Color::rgb(0, 0, 255)),
    };
    let out = with_appearance(&image, &blue);
    assert_eq!(&out.rgba[..4], &[0, 0, 128, 255], "red pattern turns blue");
    assert_eq!(&out.rgba[4..8], &[0, 0, 255, 255]);
    let faded = Appearance {
        mask_color: None,
        tint: Some(Color {
            a: 128,
            ..Color::rgb(255, 255, 255)
        }),
    };
    let out = with_appearance(&image, &faded);
    assert_eq!(
        &out.rgba[4..8],
        &[0, 0, 255, 128],
        "a white tint only fades"
    );
    assert_eq!(
        with_appearance(&image, &Appearance::default()).rgba,
        image.rgba,
        "no appearance: unchanged"
    );
}

#[test]
fn objects_on_tile_layers_leave_the_image_and_come_as_tiles() {
    use crate::tiles::look_key;
    use mapsloth_domain::color::Color;
    let mut s = scene();
    s.layers
        .push(Layer::new(LayerId(3), "Secrets", LayerKind::Gm));
    let mut roofs = Layer::new(LayerId(4), "Roofs", LayerKind::Overhead);
    roofs.tiles = true;
    s.layers.push(roofs);
    s.layers[1].tiles = true;
    s.layers[1].opacity = 0.5;
    let on = |id, layer, x| PlacedObject {
        layer: LayerId(layer),
        ..object(id, 1, x, 0.5)
    };
    let mut turned = on(1, 2, 0.5);
    turned.transform.rotation = 90.0;
    turned.transform.mirror = true;
    let mut tinted = on(2, 2, 1.5);
    tinted.appearance.tint = Some(Color::rgb(255, 0, 0));
    let mut piece = on(4, 3, 3.5);
    piece.clip = Some(vec![
        Point::new(0.0, 0.0),
        Point::new(1.0, 0.0),
        Point::new(0.0, 1.0),
    ]);
    s.objects = vec![turned, tinted, on(3, 3, 2.5), piece, on(5, 4, 3.5)];
    let options = BakeOptions {
        pixels_per_cell: 10,
    };
    let drawn = DrawnByVtt {
        doors: false,
        tiles: true,
    };
    let (levels, art) =
        for_export(&s, &fake(), &fake(), options, false, drawn, &mut unwatched).unwrap();
    let ids: Vec<u128> = art.tiles.iter().map(|t| t.object.0).collect();
    assert_eq!(
        ids,
        [1, 2, 3],
        "not the broken piece, not the Overhead layer"
    );
    let t = &art.tiles[0];
    assert_eq!(
        (t.rotation, t.mirror, t.alpha, t.hidden),
        (90.0, true, 0.5, false)
    );
    assert_eq!(
        (t.center, t.size),
        (Point::new(0.5, 0.5), Point::new(1.0, 1.0))
    );
    assert!(art.tiles[2].hidden, "a GM layer's tile is hidden");
    assert_eq!(
        art.tiles.iter().map(|t| t.sort).collect::<Vec<_>>(),
        [0, 1, 2]
    );
    // One image per look: the plain one is shared, the tinted one its own.
    assert_eq!(art.tile_images.len(), 2);
    assert_eq!(art.tiles[0].key, art.tiles[2].key);
    assert_eq!(art.tiles[1].key, look_key(&s.objects[1]));
    assert_ne!(art.tiles[0].key, art.tiles[1].key);
    let tinted = art
        .tile_images
        .iter()
        .find(|i| i.key == art.tiles[1].key)
        .unwrap();
    assert_eq!(
        &tinted.image.rgba[8..12],
        &[255, 0, 0, 255],
        "tinted blue → red shading"
    );
    // The tiles' cells show the background; the piece and the roof stay.
    let image = &levels[0].baked;
    for x in [5, 15, 25] {
        assert_eq!(pixel(image, x, 5), BACKGROUND, "cell at {x}");
    }
    assert_ne!(pixel(image, 31, 1), BACKGROUND, "the broken piece is baked");
    // Without tiles (Universal VTT) everything is baked.
    let (levels, art) = for_export(
        &s,
        &fake(),
        &fake(),
        options,
        false,
        DrawnByVtt::default(),
        &mut unwatched,
    )
    .unwrap();
    assert!(art.tiles.is_empty());
    assert_ne!(pixel(&levels[0].baked, 25, 5), BACKGROUND);
}

#[test]
fn hidden_or_switched_off_layers_send_no_tiles() {
    use crate::tiles::tiled;
    let mut s = scene();
    s.layers[1].tiles = true;
    s.objects = vec![object(1, 1, 0.5, 0.5)];
    s.layers[1].visible = false;
    assert!(tiled(&s).is_empty(), "a hidden layer");
    s.layers[1].visible = true;
    s.layers[1].tiles = false;
    assert!(tiled(&s).is_empty());
    assert!(
        Layer::new(LayerId(9), "GM", LayerKind::Gm).tiles,
        "GM layers by default"
    );
}

#[test]
fn a_gm_layer_sent_as_tiles_leaves_no_foreground() {
    let mut s = scene();
    s.layers.push(Layer::new(LayerId(3), "GM", LayerKind::Gm));
    s.objects = vec![PlacedObject {
        layer: LayerId(3),
        ..object(1, 1, 0.5, 0.5)
    }];
    let front = |tiles| export_levels(&s, tiles)[0].1;
    assert!(front(false), "baked into the foreground without tiles");
    assert!(!front(true), "a hidden tile instead");
    let options = BakeOptions {
        pixels_per_cell: 10,
    };
    let drawn = DrawnByVtt {
        doors: false,
        tiles: true,
    };
    let (levels, _) =
        for_export(&s, &fake(), &fake(), options, true, drawn, &mut unwatched).unwrap();
    assert!(levels[0].foreground.is_none(), "as the summary said");
}

#[test]
fn an_area_bakes_the_same_pixels_as_the_whole_map() {
    let f = fake();
    let mut s = scene();
    s.size = Point::new(8.0, 6.0);
    // Objects across cell borders, turned, and at the edge of the area.
    s.objects.push(object(1, 1, 2.5, 1.75));
    s.objects.push(object(2, 3, 3.0, 3.0));
    s.objects.push(object(3, 1, 6.2, 4.4));
    let mut turned = object(4, 1, 4.9, 2.1);
    turned.transform.rotation = 30.0;
    s.objects.push(turned);
    let options = BakeOptions {
        pixels_per_cell: 10,
    };
    let whole = bake(&s, &f, &f, options).unwrap();
    for area in [
        [2.5, 1.25, 4.0, 3.0],
        [0.0, 0.0, 3.0, 2.0],
        [5.0, 3.5, 3.0, 2.5],
    ] {
        let part = bake_area(&s, &f, &f, area, options).unwrap();
        assert_eq!(part.image, crop(&whole.image, area, 10), "area {area:?}");
    }
}

#[test]
fn a_framed_area_starts_at_the_corner_on_whole_cells() {
    let mut s = scene();
    s.size = Point::new(40.0, 30.0);
    s.objects.push(object(1, 1, 12.5, 7.5));
    let (cut, area) = framed(s.clone(), [10.5, 5.25, 4.0, 3.0]);
    assert_eq!(cut.size, Point::new(5.0, 4.0), "the whole cells around it");
    assert_eq!(area, [0.5, 0.25, 4.0, 3.0]);
    assert_eq!(cut.objects[0].transform.position, Point::new(2.5, 2.5));
    // Hex rows stagger: the cut starts on an even row.
    s.grid.kind = GridKind::HexRow;
    let (cut, area) = framed(s, [10.5, 5.25, 4.0, 3.0]);
    assert_eq!(area, [0.5, 1.25, 4.0, 3.0]);
    assert_eq!(cut.objects[0].transform.position, Point::new(2.5, 3.5));
}

#[test]
fn an_area_bakes_tiled_floors_and_terrain_without_seams() {
    use mapsloth_domain::{fill::Fill, id::FillId};
    let f = fake();
    let mut s = scene();
    s.size = Point::new(8.0, 6.0);
    // A floor tiled at 1.5 cells, so a whole-cell shift would move its
    // pattern if it were anchored to the cut.
    s.fills.push(Fill {
        id: FillId(1),
        layer: LayerId(1),
        polygon: vec![
            Point::new(0.5, 0.5),
            Point::new(7.5, 0.5),
            Point::new(7.5, 5.5),
            Point::new(0.5, 5.5),
        ],
        texture: hash(1),
        scale: 1.5,
        rotation: 0.0,
        shade: 0.0,
        tint: None,
        opaque: Opaque::default(),
    });
    let mut t = Terrain::with_slots(s.size, 2);
    t.slots[0] = Some(hash(1));
    t.slots[1] = Some(hash(2));
    for y in 0..t.height {
        for x in 0..t.width {
            let i = t.index(x, y);
            let w = ((x * 37 + y * 11) % 256) as u8;
            t.sample_mut(i).copy_from_slice(&[255 - w, w]);
        }
    }
    s.terrain = Some(t);
    let options = BakeOptions {
        pixels_per_cell: 10,
    };
    let whole = bake(&s, &f, &f, options).unwrap();
    for area in [
        [2.5, 1.25, 4.0, 3.0],
        [1.0, 1.0, 3.0, 3.0],
        [5.0, 3.5, 3.0, 2.5],
    ] {
        let part = bake_area(&s, &f, &f, area, options).unwrap();
        assert_eq!(part.image, crop(&whole.image, area, 10), "area {area:?}");
    }
}

#[test]
fn an_area_bakes_liquids_and_paths_without_seams() {
    let f = fake();
    let mut s = scene();
    s.size = Point::new(8.0, 6.0);
    s.fluids.push(Fluid {
        id: FluidId(1),
        layer: None,
        kind: FluidKind::Water,
        polygon: vec![
            Point::new(1.3, 0.7),
            Point::new(6.6, 1.2),
            Point::new(5.9, 4.8),
            Point::new(1.1, 4.2),
        ],
        holes: Vec::new(),
        depth: 1.0,
        flow: None,
        gameplay: Vec::new(),
        opaque: Opaque::default(),
    });
    s.paths.push(Path {
        id: PathId(1),
        layer: None,
        points: vec![
            Point::new(0.2, 5.1),
            Point::new(3.7, 2.4),
            Point::new(7.8, 3.3),
        ],
        width: 1.0,
        texture: hash(1),
        closed: false,
        smooth: true,
        fade: 0.5,
        opaque: Opaque::default(),
    });
    let options = BakeOptions {
        pixels_per_cell: 10,
    };
    let whole = bake(&s, &f, &f, options).unwrap();
    for area in [
        [2.5, 1.25, 4.0, 3.0],
        [1.0, 1.0, 3.0, 3.0],
        [5.0, 3.5, 3.0, 2.5],
    ] {
        let part = bake_area(&s, &f, &f, area, options).unwrap();
        assert_eq!(part.image, crop(&whole.image, area, 10), "area {area:?}");
    }
}
