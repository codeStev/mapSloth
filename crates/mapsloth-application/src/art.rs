//! Door and portal images (ADR-0066) as placed objects, so the editor and
//! the bake draw them like any object, with the wall art: a door's image in
//! its span, turned along the wall and stretched to the span (a double
//! door: the image in each half, the right one mirrored); a portal end's
//! image filling its area, turned by its facing.
//!
//! A door can be shown part-way open as Foundry VTT v14 animates it
//! (`DoorMesh`), for previewing its opening (ADR-0069).

use std::f64::consts::{FRAC_PI_2, PI};

use mapsloth_domain::{
    color::{Appearance, Color},
    door::{Door, DoorAnimation, DoorState, Hinge, OpenStyle, SwingSide},
    geometry::{Point, Rect, Transform},
    id::{DoorId, LayerId, ObjectId},
    opaque::Opaque,
    portal::{Anchor, Target},
    scene::{ContentHash, PlacedObject, Scene},
};

use crate::{
    breaking::{self, BreakOptions, Cut},
    ports::{ASSET_PIXELS_PER_CELL, AssetLookup},
};

/// How long a door takes to open or close, in seconds (Foundry's default
/// `animation.duration`, 750 ms, which the export keeps).
pub const DOOR_OPENING: f64 = 0.75;
/// How long a previewed door stays open before it closes, in seconds.
pub const DOOR_HOLD: f64 = 0.6;
/// The grid size (pixels per cell) Foundry's scale changes are judged at:
/// the export's default resolution.
const FOUNDRY_GRID: f64 = 100.0;

/// A door shown part-way open (ADR-0069).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DoorPreview {
    /// The door.
    pub door: DoorId,
    /// How far through its opening, 0 (closed) to 1 (open), in time; eased
    /// like Foundry's.
    pub open: f64,
}

/// How far open a previewed door is `seconds` after the preview started:
/// it opens, stays open a moment and closes; `None` once it is over.
pub fn preview_progress(seconds: f64) -> Option<f64> {
    let t = seconds.max(0.0);
    if t < DOOR_OPENING {
        Some(t / DOOR_OPENING)
    } else if t < DOOR_OPENING + DOOR_HOLD {
        Some(1.0)
    } else if t < 2.0 * DOOR_OPENING + DOOR_HOLD {
        Some(1.0 - (t - DOOR_OPENING - DOOR_HOLD) / DOOR_OPENING)
    } else {
        None
    }
}

/// The images of the current level's doors (if `doors`; `preview` shows
/// one part-way open) and portal ends.
pub fn placed(
    scene: &Scene,
    assets: &dyn AssetLookup,
    doors: bool,
    preview: Option<DoorPreview>,
) -> Vec<PlacedObject> {
    let mut out = Vec::new();
    if doors {
        for door in scene.level_doors() {
            let open = preview
                .filter(|p| p.door == door.id)
                .map_or(0.0, |p| p.open);
            out.extend(door_leaves(scene, door, assets, open));
        }
    }
    let level = scene.level.id;
    for portal in &scene.portals {
        let here = portal.shows_on(level);
        if here && let Some(o) = anchor_image(&portal.anchor, assets) {
            out.push(o);
        }
        // A target on this map: on its own level, else the portal's.
        if let Target::Here(target) = &portal.target {
            let shown = target.level.map_or(here, |l| l == level);
            if shown && let Some(o) = anchor_image(target, assets) {
                out.push(o);
            }
        }
    }
    out
}

/// An image as an object (not part of the map: no id, no layer).
fn object(asset: &ContentHash, transform: Transform) -> PlacedObject {
    PlacedObject {
        id: ObjectId(0),
        layer: LayerId(0),
        asset: asset.clone(),
        transform,
        appearance: Default::default(),
        clip: None,
        opaque: Opaque::default(),
    }
}

/// How a door from `a` to `b` opens in Foundry's terms (ADR-0069): its
/// wall from the hinge end on, and Foundry's `animation.direction` (1:
/// clockwise around the hinge, a sliding door retracting towards it; -1
/// the other way).
pub fn foundry_opening(animation: &DoorAnimation, a: Point, b: Point) -> (Point, Point, f64) {
    // A double door's leaves hinge at both ends.
    let swapped = animation.hinge == Hinge::End && !animation.double;
    let (from, to) = if swapped { (b, a) } else { (a, b) };
    let direction = match animation.style {
        OpenStyle::Swing | OpenStyle::Swivel => {
            // The side is seen from the door's start: from its end the
            // other way round.
            if (animation.side == SwingSide::Right) != swapped {
                1.0
            } else {
                -1.0
            }
        }
        OpenStyle::Slide | OpenStyle::Ascend | OpenStyle::Descend => 1.0,
    };
    (from, to, direction)
}

/// Foundry's easing of door animations (`easeInOutCosine`).
fn eased(t: f64) -> f64 {
    (1.0 - (PI * t.clamp(0.0, 1.0)).cos()) * 0.5
}

/// A door's image `open` (0..=1 in time) of the way open, as Foundry's
/// `DoorMesh` draws it: one leaf, or two for a double door. Closed, a leaf
/// is centred on its span (half the span for a double door's), turned along
/// the wall, as long as the span and as high as the image's own size.
pub fn door_leaves(
    scene: &Scene,
    door: &Door,
    assets: &dyn AssetLookup,
    open: f64,
) -> Vec<PlacedObject> {
    let Some(art) = door.art.as_ref() else {
        return Vec::new();
    };
    let Some((a, b)) = scene.wall(door.wall).and_then(|w| door.endpoints(w)) else {
        return Vec::new();
    };
    let base = assets.base_size(art);
    if a.distance(b) <= 0.0 || base.x <= 0.0 || base.y <= 0.0 {
        return Vec::new();
    }
    let leaves: &[Leaf] = if door.animation.double {
        &[Leaf::Left, Leaf::Right]
    } else {
        &[Leaf::Single]
    };
    if door.state == DoorState::Broken {
        let style = door.animation.style;
        return leaves
            .iter()
            .flat_map(|&leaf| {
                let whole = leaf_object(art, base, style, leaf, (a, b, 1.0), 0.0);
                shattered(whole, base, seed(door.id.0) ^ leaf as u64)
            })
            .collect();
    }
    let e = eased(open);
    let (a, b, direction) = foundry_opening(&door.animation, a, b);
    leaves
        .iter()
        .map(|&leaf| leaf_object(art, base, door.animation.style, leaf, (a, b, direction), e))
        .collect()
}

/// A seed from an id (folded to 64 bits).
pub fn seed(id: u128) -> u64 {
    (id ^ (id >> 64)) as u64
}

/// How far from a broken door leaf's middle (image units) the pieces
/// wholly inside are knocked out.
const KNOCKED_OUT: f64 = 0.27;

/// A broken door's leaf (ADR-0070): its image cracked from its middle,
/// the pieces there knocked out.
fn shattered(leaf: PlacedObject, base: Point, seed: u64) -> Vec<PlacedObject> {
    let options = BreakOptions {
        pieces: 12,
        roughness: 0.6,
        seed,
    };
    let cut = Cut::Impacts(vec![leaf.transform.position]);
    let pieces = breaking::fracture(&leaf, base, &cut, options);
    // The small shards around the impact: wholly near the middle.
    let middle = |piece: &Vec<Point>| {
        piece
            .iter()
            .all(|p| (p.x - 0.5).hypot(p.y - 0.5) < KNOCKED_OUT)
    };
    let kept: Vec<PlacedObject> = pieces
        .iter()
        .filter(|p| !middle(p))
        .map(|clip| PlacedObject {
            clip: Some(clip.clone()),
            ..leaf.clone()
        })
        .collect();
    if kept.is_empty() { vec![leaf] } else { kept }
}

/// One of Foundry's door styles (`DOOR_STYLES`).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Leaf {
    Single,
    Left,
    Right,
}

/// A leaf of a door from `a` to `b`, eased `e` of the way open.
fn leaf_object(
    art: &ContentHash,
    base: Point,
    style: OpenStyle,
    leaf: Leaf,
    (a, b, sense): (Point, Point, f64),
    e: f64,
) -> PlacedObject {
    let along = |t: f64| Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
    let angle = (b.y - a.y).atan2(b.x - a.x);
    let span = a.distance(b);
    let midpoint = matches!(
        style,
        OpenStyle::Ascend | OpenStyle::Descend | OpenStyle::Swivel
    );
    // Pivot, length, the closed rotation and direction (Foundry turns the
    // right leaf half round and flips it upside down).
    let (pivot, length, rotation, direction) = match (leaf, midpoint) {
        (Leaf::Single, true) => (along(0.5), span, angle, sense),
        (Leaf::Single, false) => (a, span, angle, sense),
        (Leaf::Left, true) => (along(0.25), span / 2.0, angle, sense),
        (Leaf::Left, false) => (a, span / 2.0, angle, sense),
        (Leaf::Right, true) => (along(0.75), span / 2.0, angle - PI, -sense),
        (Leaf::Right, false) => (b, span / 2.0, angle - PI, -sense),
    };
    // Foundry's sprite scales (canvas pixels per image pixel), for the
    // scale changes it adds to them.
    let (fx, fy) = (
        length * FOUNDRY_GRID / (base.x * ASSET_PIXELS_PER_CELL),
        FOUNDRY_GRID / ASSET_PIXELS_PER_CELL,
    );
    let mut position = pivot;
    let mut turned = rotation;
    let (mut grow, mut tint, mut alpha) = (0.0, 1.0, 1.0);
    match style {
        OpenStyle::Swing | OpenStyle::Swivel => turned += FRAC_PI_2 * direction * e,
        OpenStyle::Slide => {
            // Retracts towards a (a double door's right leaf towards b).
            let m = if leaf == Leaf::Single { 1.0 } else { 0.5 };
            position.x += (a.x - b.x) * direction * m * e;
            position.y += (a.y - b.y) * direction * m * e;
        }
        OpenStyle::Ascend => {
            grow = 0.1 * e;
            tint = 1.0 - e * (1.0 - f64::from(0x22) / 255.0);
            alpha = 1.0 - 0.25 * e;
        }
        OpenStyle::Descend => {
            grow = -0.05 * e;
            tint = 1.0 - e * (1.0 - f64::from(0x66) / 255.0);
        }
    }
    let (kx, ky) = ((fx + grow) / fx, (fy + grow) / fy);
    let drawn = length * kx;
    // The sprite's anchor (its middle, or its left end) sits on the pivot.
    let offset = if midpoint { 0.0 } else { drawn / 2.0 };
    // Along the wall (exactly) unless turned.
    let (dx, dy) = if turned == rotation {
        let sign = if leaf == Leaf::Right { -1.0 } else { 1.0 };
        (sign * (b.x - a.x) / span, sign * (b.y - a.y) / span)
    } else {
        (turned.cos(), turned.sin())
    };
    let centre = Point::new(position.x + offset * dx, position.y + offset * dy);
    // Half round and upside down is the same as mirrored left to right.
    let flipped = leaf == Leaf::Right;
    let mut o = object(
        art,
        Transform {
            position: centre,
            rotation: (if flipped { turned + PI } else { turned }).to_degrees(),
            scale: Point::new(drawn / base.x, ky),
            mirror: flipped,
        },
    );
    if tint < 1.0 || alpha < 1.0 {
        let c = |v: f64| (v * 255.0).round() as u8;
        o.appearance = Appearance {
            tint: Some(Color {
                r: c(tint),
                g: c(tint),
                b: c(tint),
                a: c(alpha),
            }),
            ..Appearance::default()
        };
    }
    o
}

/// A portal end's image, filling its area turned by its facing.
fn anchor_image(anchor: &Anchor, assets: &dyn AssetLookup) -> Option<PlacedObject> {
    let art = anchor.art.as_ref()?;
    Some(object(
        art,
        fill(anchor.rect, anchor.facing, assets.base_size(art)),
    ))
}

/// The transform that makes an image of size `base` cover `rect` when
/// turned by `facing` degrees (a quarter turn swaps width and height).
fn fill(rect: Rect, facing: f64, base: Point) -> Transform {
    let (w, h) = (rect.max.x - rect.min.x, rect.max.y - rect.min.y);
    let quarter = (facing.rem_euclid(180.0) - 90.0).abs() < 45.0;
    let (w, h) = if quarter { (h, w) } else { (w, h) };
    Transform {
        position: Point::new(
            (rect.min.x + rect.max.x) / 2.0,
            (rect.min.y + rect.max.y) / 2.0,
        ),
        rotation: facing,
        scale: Point::new(w / base.x.max(1e-6), h / base.y.max(1e-6)),
        mirror: false,
    }
}

#[cfg(test)]
mod tests {
    use mapsloth_domain::{
        door::{DoorAnimation, DoorKind, DoorState},
        id::{AnchorId, DoorId, PortalId, WallId},
        portal::{Portal, Trigger},
        wall::{Blocking, Wall},
    };

    use std::sync::Arc;

    use mapsloth_domain::id::LevelId;

    use super::*;
    use crate::{
        document::new_scene,
        ports::{DecodedImage, SequentialIdGenerator},
    };

    fn hash(n: u8) -> ContentHash {
        ContentHash::parse(&format!("sha256-{}", format!("{n:02x}").repeat(32))).unwrap()
    }

    /// Every asset is 1 × 2 cells.
    struct Tall;
    impl AssetLookup for Tall {
        fn base_size(&self, _: &ContentHash) -> Point {
            Point::new(1.0, 2.0)
        }
        fn texture(&self, _: &ContentHash) -> Option<Arc<DecodedImage>> {
            None
        }
        fn colorable(&self, _: &ContentHash) -> bool {
            false
        }
    }

    #[test]
    fn a_door_image_lies_along_its_span() {
        let mut scene = new_scene(&mut SequentialIdGenerator::default());
        scene.walls.push(Wall {
            id: WallId(1),
            points: vec![Point::new(0.0, 0.0), Point::new(0.0, 8.0)],
            blocks: Blocking::default(),
            style: None,
            thickness: None,
            levels: Vec::new(),
            opaque: Opaque::default(),
        });
        let mut door = Door {
            id: DoorId(2),
            wall: WallId(1),
            segment: 0,
            span: (0.25, 0.5),
            kind: DoorKind::Door,
            state: DoorState::Closed,
            art: Some(hash(3)),
            animation: Default::default(),
            opaque: Opaque::default(),
        };
        scene.doors.push(door.clone());
        let [o] = placed(&scene, &Tall, true, None).try_into().unwrap();
        assert_eq!(o.transform.position, Point::new(0.0, 3.0));
        assert_eq!(o.transform.rotation, 90.0, "turned along the wall");
        assert_eq!(
            o.transform.scale,
            Point::new(2.0, 1.0),
            "2 cells long, own height"
        );
        assert!(
            placed(&scene, &Tall, false, None).is_empty(),
            "left out for Foundry"
        );
        door.art = None;
        scene.doors[0] = door;
        assert!(placed(&scene, &Tall, true, None).is_empty());
    }

    /// A scene with a door from (0, 0) to (4, 0) opening `style`.
    fn door_scene(style: OpenStyle, double: bool) -> Scene {
        let mut scene = new_scene(&mut SequentialIdGenerator::default());
        scene.walls.push(Wall {
            id: WallId(1),
            points: vec![Point::new(0.0, 0.0), Point::new(8.0, 0.0)],
            blocks: Blocking::default(),
            style: None,
            thickness: None,
            levels: Vec::new(),
            opaque: Opaque::default(),
        });
        scene.doors.push(Door {
            id: DoorId(2),
            wall: WallId(1),
            segment: 0,
            span: (0.0, 0.5),
            kind: DoorKind::Door,
            state: DoorState::Closed,
            art: Some(hash(3)),
            animation: DoorAnimation {
                style,
                double,
                ..DoorAnimation::default()
            },
            opaque: Opaque::default(),
        });
        scene
    }

    fn leaves(scene: &Scene, open: f64) -> Vec<Transform> {
        let preview = DoorPreview {
            door: DoorId(2),
            open,
        };
        placed(scene, &Tall, true, Some(preview))
            .into_iter()
            .map(|o| o.transform)
            .collect()
    }

    fn near(a: Point, b: Point) -> bool {
        a.distance(b) < 1e-9
    }

    #[test]
    fn a_swinging_door_turns_a_quarter_on_its_hinge() {
        let scene = door_scene(OpenStyle::Swing, false);
        let [closed] = leaves(&scene, 0.0).try_into().unwrap();
        assert!(near(closed.position, Point::new(2.0, 0.0)));
        let [open] = leaves(&scene, 1.0).try_into().unwrap();
        // Clockwise (y down) around (0, 0): it now points down.
        assert!(near(open.position, Point::new(0.0, 2.0)), "{open:?}");
        assert!((open.rotation - 90.0).abs() < 1e-9);
        let [half] = leaves(&scene, 0.5).try_into().unwrap();
        assert!(
            (half.rotation - 45.0).abs() < 1e-9,
            "eased: half way at half time"
        );
        let [early] = leaves(&scene, 0.25).try_into().unwrap();
        assert!(early.rotation < 22.5, "eased: slow at the start");
    }

    #[test]
    fn the_hinge_end_and_side_choose_where_a_door_swings() {
        let mut scene = door_scene(OpenStyle::Swing, false);
        scene.doors[0].animation.side = SwingSide::Left;
        let [open] = leaves(&scene, 1.0).try_into().unwrap();
        assert!(near(open.position, Point::new(0.0, -2.0)), "up: {open:?}");
        scene.doors[0].animation.hinge = Hinge::End;
        let [open] = leaves(&scene, 1.0).try_into().unwrap();
        assert!(near(open.position, Point::new(4.0, -2.0)), "{open:?}");
        scene.doors[0].animation.side = SwingSide::Right;
        let [open] = leaves(&scene, 1.0).try_into().unwrap();
        assert!(near(open.position, Point::new(4.0, 2.0)), "{open:?}");
        // A sliding door slides towards its hinge end.
        scene.doors[0].animation.style = OpenStyle::Slide;
        let [open] = leaves(&scene, 1.0).try_into().unwrap();
        assert!(near(open.position, Point::new(6.0, 0.0)), "{open:?}");
    }

    #[test]
    fn a_double_door_opens_both_leaves_away_from_each_other() {
        let scene = door_scene(OpenStyle::Swing, true);
        let [left, right] = leaves(&scene, 0.0).try_into().unwrap();
        assert!(near(left.position, Point::new(1.0, 0.0)));
        assert!(near(right.position, Point::new(3.0, 0.0)));
        assert_eq!(left.scale, Point::new(2.0, 1.0), "each half the span long");
        assert!(right.mirror && !left.mirror, "the right leaf mirrored");
        let [left, right] = leaves(&scene, 1.0).try_into().unwrap();
        assert!(near(left.position, Point::new(0.0, 1.0)), "{left:?}");
        assert!(near(right.position, Point::new(4.0, 1.0)), "{right:?}");
    }

    #[test]
    fn a_sliding_door_retracts_along_the_wall() {
        let scene = door_scene(OpenStyle::Slide, false);
        let [open] = leaves(&scene, 1.0).try_into().unwrap();
        assert!(near(open.position, Point::new(-2.0, 0.0)), "{open:?}");
        assert_eq!(open.rotation, 0.0);
        let scene = door_scene(OpenStyle::Slide, true);
        let [left, right] = leaves(&scene, 1.0).try_into().unwrap();
        assert!(near(left.position, Point::new(-1.0, 0.0)), "{left:?}");
        assert!(near(right.position, Point::new(5.0, 0.0)), "{right:?}");
    }

    #[test]
    fn a_swivelling_door_turns_on_its_middle_and_a_rising_one_fades() {
        let scene = door_scene(OpenStyle::Swivel, false);
        let [open] = leaves(&scene, 1.0).try_into().unwrap();
        assert!(near(open.position, Point::new(2.0, 0.0)));
        assert!((open.rotation - 90.0).abs() < 1e-9);
        let scene = door_scene(OpenStyle::Ascend, false);
        let [o] = placed(
            &scene,
            &Tall,
            true,
            Some(DoorPreview {
                door: DoorId(2),
                open: 1.0,
            }),
        )
        .try_into()
        .unwrap();
        let tint = o.appearance.tint.expect("darkened");
        assert_eq!((tint.r, tint.a), (0x22, 191), "{tint:?}");
        assert!(
            o.transform.scale.x > 2.0 && o.transform.scale.y > 1.0,
            "grows"
        );
        let [closed] = placed(&scene, &Tall, true, None).try_into().unwrap();
        assert_eq!(closed.appearance.tint, None, "closed as drawn");
    }

    #[test]
    fn a_broken_door_is_shattered_with_its_middle_knocked_out() {
        let mut scene = door_scene(OpenStyle::Swing, false);
        scene.doors[0].state = DoorState::Broken;
        let pieces = placed(
            &scene,
            &Tall,
            true,
            Some(DoorPreview {
                door: DoorId(2),
                open: 1.0,
            }),
        );
        assert!(pieces.len() >= 3, "{}", pieces.len());
        for p in &pieces {
            let clip = p.clip.as_ref().expect("a piece");
            assert!(
                clip.iter()
                    .any(|q| (q.x - 0.5).hypot(q.y - 0.5) >= KNOCKED_OUT),
                "the middle is gone"
            );
            // Not animated: in its closed place.
            assert!(near(p.transform.position, Point::new(2.0, 0.0)));
        }
        assert_eq!(
            pieces,
            placed(&scene, &Tall, true, None),
            "the same each time"
        );
        // A double door: each leaf shattered.
        let mut scene = door_scene(OpenStyle::Swing, true);
        scene.doors[0].state = DoorState::Broken;
        let pieces = placed(&scene, &Tall, true, None);
        let mirrored = pieces.iter().filter(|p| p.transform.mirror).count();
        assert!(
            mirrored >= 2 && pieces.len() - mirrored >= 2,
            "{} {mirrored}",
            pieces.len()
        );
    }

    #[test]
    fn a_preview_opens_holds_and_closes() {
        assert_eq!(preview_progress(0.0), Some(0.0));
        assert_eq!(preview_progress(DOOR_OPENING), Some(1.0));
        assert_eq!(preview_progress(DOOR_OPENING + DOOR_HOLD / 2.0), Some(1.0));
        let closing = preview_progress(DOOR_OPENING * 1.5 + DOOR_HOLD).unwrap();
        assert!((closing - 0.5).abs() < 1e-9);
        assert_eq!(preview_progress(2.0 * DOOR_OPENING + DOOR_HOLD), None);
    }

    #[test]
    fn portal_images_fill_their_areas_on_their_levels() {
        let mut scene = new_scene(&mut SequentialIdGenerator::default());
        let other = LevelId(99);
        let anchor = |id, x: f64, level| Anchor {
            id: AnchorId(id),
            rect: Rect::spanning(Point::new(x, 0.0), Point::new(x + 2.0, 1.0)),
            facing: 90.0,
            level,
            art: Some(hash(4)),
        };
        scene.portals.push(Portal {
            id: PortalId(5),
            label: String::new(),
            anchor: anchor(6, 0.0, None),
            target: Target::Here(anchor(7, 10.0, Some(other))),
            bidirectional: true,
            trigger: Trigger::Enter,
            elevation_change: 0.0,
            active: true,
            levels: Vec::new(),
            opaque: Opaque::default(),
        });
        let shown = placed(&scene, &Tall, true, None);
        assert_eq!(shown.len(), 1, "the target is on another level");
        let t = shown[0].transform;
        assert_eq!(t.position, Point::new(1.0, 0.5));
        // Turned a quarter: its 1-cell width covers the area's height.
        assert_eq!(t.scale, Point::new(1.0, 1.0));
    }
}
