//! Property test (docs/testing-strategy.md, "Format"): any map survives
//! saving and loading unchanged, through the DTOs, `map.json` and the zip.

use mapsloth_adapter_file::FileSceneRepository;
use mapsloth_application::ports::SceneRepository;
use mapsloth_domain::{
    color::{Appearance, Color},
    door::{Door, DoorAnimation, DoorKind, DoorState, Hinge, OpenStyle, SwingSide},
    fill::Fill,
    geometry::{Point, Transform},
    id::{DoorId, FillId, LayerId, LightId, ObjectId, SceneId, WallId},
    light::Light,
    opaque::Opaque,
    scene::{ContentHash, Grid, Layer, LayerKind, PlacedObject, Scene},
    wall::{Block, Blocking, Wall},
};
use proptest::{collection::vec, option, prelude::*};

const FLOOR: LayerId = LayerId(1);
const OBJECTS: LayerId = LayerId(2);

/// Finite coordinates, as maps hold them (JSON has no NaN or infinity).
fn coordinate() -> impl Strategy<Value = f64> {
    -50.0..150.0f64
}

fn point() -> impl Strategy<Value = Point> {
    (coordinate(), coordinate()).prop_map(|(x, y)| Point::new(x, y))
}

fn color() -> impl Strategy<Value = Color> {
    any::<[u8; 4]>().prop_map(|[r, g, b, a]| Color { r, g, b, a })
}

fn hash() -> impl Strategy<Value = ContentHash> {
    any::<[u8; 32]>().prop_map(|bytes| {
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        ContentHash::parse(&format!("sha256-{hex}")).expect("a valid hash")
    })
}

fn block() -> impl Strategy<Value = Block> {
    prop_oneof![Just(Block::None), Just(Block::Limited), Just(Block::Full)]
}

fn blocking() -> impl Strategy<Value = Blocking> {
    (block(), block(), block(), block()).prop_map(|(movement, sight, light, sound)| Blocking {
        movement,
        sight,
        light,
        sound,
    })
}

fn object() -> impl Strategy<Value = PlacedObject> {
    (
        hash(),
        point(),
        -360.0..360.0f64,
        (0.1..4.0f64, 0.1..4.0f64),
        any::<bool>(),
        option::of(color()),
        option::of(color()),
    )
        .prop_map(
            |(asset, position, rotation, (sx, sy), mirror, tint, mask_color)| PlacedObject {
                id: ObjectId(0),
                layer: OBJECTS,
                asset,
                transform: Transform {
                    position,
                    rotation,
                    scale: Point::new(sx, sy),
                    mirror,
                },
                appearance: Appearance { tint, mask_color },
                clip: None,
                opaque: Opaque::default(),
            },
        )
}

fn wall() -> impl Strategy<Value = Wall> {
    let parts = (
        vec(point(), 2..6),
        blocking(),
        option::of(hash()),
        any::<bool>(),
    );
    parts.prop_map(|(points, blocks, style, shadow)| Wall {
        id: WallId(0),
        points,
        blocks,
        levels: Vec::new(),
        style,
        thickness: None,
        shadow,
        one_way: None,
        proximity: None,
        opaque: Opaque::default(),
    })
}

fn door_kind() -> impl Strategy<Value = DoorKind> {
    prop_oneof![
        Just(DoorKind::Door),
        Just(DoorKind::Secret),
        Just(DoorKind::Window),
        Just(DoorKind::Portcullis),
        Just(DoorKind::Gate),
    ]
}

fn door_state() -> impl Strategy<Value = DoorState> {
    prop_oneof![
        Just(DoorState::Closed),
        Just(DoorState::Open),
        Just(DoorState::Locked),
        Just(DoorState::Jammed),
        Just(DoorState::Broken),
    ]
}

fn open_style() -> impl Strategy<Value = OpenStyle> {
    prop_oneof![
        Just(OpenStyle::Swing),
        Just(OpenStyle::Slide),
        Just(OpenStyle::Ascend),
        Just(OpenStyle::Descend),
        Just(OpenStyle::Swivel),
    ]
}

/// A door on segment 0 of the wall it is given, with or without an image
/// (the animation is kept only with an image, ADR-0066).
fn door() -> impl Strategy<Value = Door> {
    (
        0.0..0.5f64,
        0.05..0.5f64,
        door_kind(),
        door_state(),
        option::of((hash(), open_style(), any::<bool>())),
        any::<(bool, bool)>(),
    )
        .prop_map(|(start, length, kind, state, art, (end, left))| Door {
            id: DoorId(0),
            wall: WallId(0),
            segment: 0,
            span: (start, start + length),
            kind,
            state,
            art: art.as_ref().map(|(h, ..)| h.clone()),
            animation: DoorAnimation {
                hinge: if end { Hinge::End } else { Hinge::Start },
                side: if left {
                    SwingSide::Left
                } else {
                    SwingSide::Right
                },
                ..art.map_or_else(Default::default, |(_, style, double)| DoorAnimation {
                    style,
                    double,
                    ..DoorAnimation::default()
                })
            },
            sound: None,
            opaque: Opaque::default(),
        })
}

fn light() -> impl Strategy<Value = Light> {
    (
        point(),
        0.0..20.0f64,
        0.0..20.0f64,
        color(),
        0.0..2.0f64,
        any::<bool>(),
        prop_oneof![Just(360.0), 1.0..360.0f64],
        0.0..360.0f64,
    )
        .prop_map(
            |(position, bright, extra, color, intensity, on, angle, rotation)| Light {
                id: LightId(0),
                position,
                bright,
                dim: bright + extra,
                color,
                intensity,
                on,
                angle,
                rotation,
                levels: Vec::new(),
                animation: None,
                opaque: Opaque::default(),
            },
        )
}

fn fill() -> impl Strategy<Value = Fill> {
    (
        vec(point(), 3..7),
        hash(),
        0.1..8.0f64,
        0.0..360.0f64,
        0.0..1.0f64,
        option::of(color()),
    )
        .prop_map(|(polygon, texture, scale, rotation, shade, tint)| Fill {
            id: FillId(0),
            layer: FLOOR,
            polygon,
            texture,
            scale,
            rotation,
            shade,
            tint,
            opaque: Opaque::default(),
        })
}

prop_compose! {
    fn scene()(
        name in "[A-Za-z0-9 äöü'-]{0,24}",
        size in (1.0..200.0f64, 1.0..200.0f64),
        darkness in 0.0..1.0f64,
        objects in vec(object(), 0..8),
        walls in vec(wall(), 0..5),
        doors in vec(door(), 0..5),
        lights in vec(light(), 0..4),
        fills in vec(fill(), 0..3),
    ) -> Scene {
        let mut scene = Scene::new(
            SceneId(7),
            name,
            Grid::default(),
            Point::new(size.0, size.1),
            vec![
                Layer::new(FLOOR, "Floor", LayerKind::Raster),
                Layer::new(OBJECTS, "Objects", LayerKind::Objects),
            ],
        );
        scene.darkness = darkness;
        // Ids from 100 up, unique across element kinds.
        let mut next = 100u128..;
        let mut id = || next.next().expect("enough ids");
        scene.objects = objects
            .into_iter()
            .map(|o| PlacedObject { id: ObjectId(id()), ..o })
            .collect();
        scene.walls = walls.into_iter().map(|w| Wall { id: WallId(id()), ..w }).collect();
        // Each door goes on a wall in turn (and is dropped without walls).
        let wall_ids: Vec<WallId> = scene.walls.iter().map(|w| w.id).collect();
        scene.doors = doors
            .into_iter()
            .zip(wall_ids.iter().cycle())
            .map(|(d, wall)| Door { id: DoorId(id()), wall: *wall, ..d })
            .collect();
        scene.lights = lights.into_iter().map(|l| Light { id: LightId(id()), ..l }).collect();
        scene.fills = fills.into_iter().map(|f| Fill { id: FillId(id()), ..f }).collect();
        scene
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn any_map_survives_saving_and_loading(scene in scene()) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("map.slothmap");
        let repository = FileSceneRepository;
        repository.save(&scene, &path).unwrap();
        let loaded = repository.load(&path).unwrap();
        prop_assert_eq!(&loaded, &scene);
        // And again: nothing drifts from one save to the next.
        let again = dir.path().join("again.slothmap");
        repository.save(&loaded, &again).unwrap();
        prop_assert_eq!(repository.load(&again).unwrap(), scene);
    }
}
