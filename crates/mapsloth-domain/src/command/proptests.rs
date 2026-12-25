//! Property tests (ADR-0006, ADR-0010): for any command that applies, the
//! inverse it returns restores the scene exactly, and the inverse of that
//! inverse redoes it.

use std::sync::Arc;

use proptest::prelude::*;

use super::*;
use crate::{
    color::Color,
    geometry::Point,
    id::SceneId,
    scene::{ContentHash, Grid, Layer, LayerKind},
    wall::Blocking,
};

const FLOOR: LayerId = LayerId(1);
const OBJECTS: LayerId = LayerId(2);

fn scene() -> Scene {
    let mut scene = Scene::new(
        SceneId(1),
        "test",
        Grid::default(),
        Point::new(30.0, 20.0),
        vec![
            Layer::new(FLOOR, "Floor", LayerKind::Raster),
            Layer::new(OBJECTS, "Objects", LayerKind::Objects),
        ],
    );
    for id in 1..=3 {
        scene
            .objects
            .push(object(id, Transform::at(Point::new(id as f64, 1.0))));
    }
    scene
        .walls
        .push(wall(1, vec![Point::new(0.0, 0.0), Point::new(3.0, 0.0)]));
    scene.lights.push(light(1, Point::new(2.0, 2.0)));
    scene
}

fn hash() -> ContentHash {
    ContentHash::parse(&format!("sha256-{}", "a".repeat(64))).unwrap()
}

fn object(id: u128, transform: Transform) -> PlacedObject {
    PlacedObject {
        id: ObjectId(id),
        layer: OBJECTS,
        asset: hash(),
        transform,
        appearance: Default::default(),
        clip: None,
        opaque: Default::default(),
    }
}

fn wall(id: u128, points: Vec<Point>) -> Wall {
    Wall {
        id: WallId(id),
        points,
        blocks: Blocking::WALL,
        levels: Vec::new(),
        style: None,
        thickness: None,
        shadow: false,
        one_way: None,
        proximity: None,
        opaque: Default::default(),
    }
}

fn light(id: u128, position: Point) -> Light {
    Light {
        id: LightId(id),
        position,
        bright: 2.0,
        dim: 4.0,
        color: Color::from_hex("#ffffff").unwrap(),
        intensity: 1.0,
        on: true,
        angle: 360.0,
        rotation: 0.0,
        levels: Vec::new(),
        animation: None,
        opaque: Default::default(),
    }
}

fn point() -> impl Strategy<Value = Point> {
    (0.0..30.0, 0.0..20.0).prop_map(|(x, y)| Point::new(x, y))
}

fn transform() -> impl Strategy<Value = Transform> {
    (point(), 0.0..360.0, 0.25..4.0, 0.25..4.0, any::<bool>()).prop_map(
        |(position, rotation, sx, sy, mirror)| Transform {
            position,
            rotation,
            scale: Point::new(sx, sy),
            mirror,
        },
    )
}

fn color() -> impl Strategy<Value = Option<Color>> {
    prop::option::of(
        (any::<u8>(), any::<u8>(), any::<u8>())
            .prop_map(|(r, g, b)| Color::from_hex(&format!("#{r:02x}{g:02x}{b:02x}")).unwrap()),
    )
}

/// A command on the fixture scene, chosen by proptest. Ids 1..=3 exist,
/// 10.. are new; `pick` chooses among existing objects.
fn command() -> impl Strategy<Value = Arc<dyn Command>> {
    prop_oneof![
        (10u128..20, transform()).prop_map(|(id, t)| {
            Arc::new(PlaceObjectCommand::on_top(object(id, t))) as Arc<dyn Command>
        }),
        (1u128..=3).prop_map(|id| Arc::new(RemoveObjectCommand { id: ObjectId(id) }) as _),
        (1u128..=3, transform()).prop_map(|(id, transform)| {
            Arc::new(TransformObjectCommand {
                id: ObjectId(id),
                transform,
            }) as _
        }),
        (1u128..=3, color(), color()).prop_map(|(id, tint, mask_color)| {
            Arc::new(SetAppearanceCommand {
                id: ObjectId(id),
                appearance: Appearance { tint, mask_color },
            }) as _
        }),
        (10u128..20, prop::collection::vec(point(), 2..6)).prop_map(|(id, points)| {
            Arc::new(AddWallCommand {
                wall: wall(id, points),
                at: None,
            }) as _
        }),
        prop::collection::vec(point(), 2..6).prop_map(|points| {
            Arc::new(SetWallCommand {
                wall: wall(1, points),
            }) as _
        }),
        Just(Arc::new(RemoveWallCommand { id: WallId(1) }) as _),
        (10u128..20, point()).prop_map(|(id, p)| {
            Arc::new(AddLightCommand {
                light: light(id, p),
                at: None,
            }) as _
        }),
        point().prop_map(|p| Arc::new(SetLightCommand { light: light(1, p) }) as _),
        Just(Arc::new(RemoveLightCommand { id: LightId(1) }) as _),
    ]
}

proptest! {
    #[test]
    fn inverse_restores_and_its_inverse_redoes(command in command()) {
        let start = scene();
        let mut scene = start.clone();
        let inverse = command.apply(&mut scene).expect("fixture commands apply");
        let end = scene.clone();
        let redo = inverse.apply(&mut scene).expect("inverses apply");
        prop_assert_eq!(&scene, &start);
        redo.apply(&mut scene).expect("redo applies");
        prop_assert_eq!(&scene, &end);
    }

    #[test]
    fn a_failed_command_leaves_the_scene_unchanged(id in 4u128..100, transform in transform()) {
        let start = scene();
        let mut scene = start.clone();
        let result = TransformObjectCommand { id: ObjectId(id), transform }.apply(&mut scene);
        prop_assert!(result.is_err());
        prop_assert_eq!(&scene, &start);
    }
}
