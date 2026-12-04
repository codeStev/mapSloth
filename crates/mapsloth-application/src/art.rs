//! Door and portal images (ADR-0066) as placed objects, so the editor and
//! the bake draw them like any object, with the wall art: a door's image in
//! its span, turned along the wall and stretched to the span; a portal
//! end's image filling its area, turned by its facing.

use mapsloth_domain::{
    door::Door,
    geometry::{Point, Rect, Transform},
    id::{LayerId, ObjectId},
    opaque::Opaque,
    portal::{Anchor, Target},
    scene::{ContentHash, PlacedObject, Scene},
};

use crate::ports::AssetLookup;

/// The images of the current level's doors (if `doors`) and portal ends.
pub fn placed(scene: &Scene, assets: &dyn AssetLookup, doors: bool) -> Vec<PlacedObject> {
    let mut out = Vec::new();
    if doors {
        for door in scene.level_doors() {
            if let Some(o) = door_image(scene, door, assets) {
                out.push(o);
            }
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

/// A door's image: centred on its span, turned along the wall, as long as
/// the span and as high as the image's own size.
pub fn door_image(scene: &Scene, door: &Door, assets: &dyn AssetLookup) -> Option<PlacedObject> {
    let art = door.art.as_ref()?;
    let (a, b) = door.endpoints(scene.wall(door.wall)?)?;
    let length = a.distance(b);
    let base = assets.base_size(art);
    if length <= 0.0 || base.x <= 0.0 {
        return None;
    }
    Some(object(
        art,
        Transform {
            position: Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0),
            rotation: (b.y - a.y).atan2(b.x - a.x).to_degrees(),
            scale: Point::new(length / base.x, 1.0),
            mirror: false,
        },
    ))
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
        door::{DoorKind, DoorState},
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
        let [o] = placed(&scene, &Tall, true).try_into().unwrap();
        assert_eq!(o.transform.position, Point::new(0.0, 3.0));
        assert_eq!(o.transform.rotation, 90.0, "turned along the wall");
        assert_eq!(
            o.transform.scale,
            Point::new(2.0, 1.0),
            "2 cells long, own height"
        );
        assert!(
            placed(&scene, &Tall, false).is_empty(),
            "left out for Foundry"
        );
        door.art = None;
        scene.doors[0] = door;
        assert!(placed(&scene, &Tall, true).is_empty());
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
        let shown = placed(&scene, &Tall, true);
        assert_eq!(shown.len(), 1, "the target is on another level");
        let t = shown[0].transform;
        assert_eq!(t.position, Point::new(1.0, 0.5));
        // Turned a quarter: its 1-cell width covers the area's height.
        assert_eq!(t.scale, Point::new(1.0, 1.0));
    }
}
