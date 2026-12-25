//! Every command applies, inverts and refuses bad input (ADR-0006).

use super::*;
use crate::{
    color::Color,
    door::DoorState,
    fluid::FluidKind,
    geometry::Point,
    id::{FluidId, SceneId},
    scene::{ContentHash, Grid, GridKind, Layer, LayerKind},
    wall::Blocking,
};

const FLOOR: LayerId = LayerId(1);
const OBJECTS: LayerId = LayerId(2);

fn scene() -> Scene {
    Scene::new(
        SceneId(1),
        "test",
        Grid::default(),
        Point::new(30.0, 20.0),
        vec![
            Layer::new(FLOOR, "Floor", LayerKind::Raster),
            Layer::new(OBJECTS, "Objects", LayerKind::Objects),
        ],
    )
}

fn object(id: u128) -> PlacedObject {
    PlacedObject {
        id: ObjectId(id),
        layer: OBJECTS,
        asset: ContentHash::parse(&format!("sha256-{}", "a".repeat(64))).unwrap(),
        transform: Transform::at(Point::new(id as f64, 1.0)),
        appearance: Default::default(),
        clip: None,
        opaque: Default::default(),
    }
}

fn floor_fill(id: u128, layer: LayerId) -> Fill {
    Fill {
        id: FillId(id),
        layer,
        polygon: vec![
            Point::new(0.0, 0.0),
            Point::new(4.0, 0.0),
            Point::new(4.0, 4.0),
        ],
        texture: ContentHash::parse(&format!("sha256-{}", "b".repeat(64))).unwrap(),
        scale: 1.0,
        rotation: 0.0,
        shade: 0.0,
        tint: None,
        opaque: Default::default(),
    }
}

fn wall(id: u128) -> Wall {
    Wall {
        id: WallId(id),
        points: vec![Point::new(0.0, 0.0), Point::new(3.0, 0.0)],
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

fn door(id: u128, wall: u128) -> Door {
    Door {
        id: DoorId(id),
        wall: WallId(wall),
        segment: 0,
        span: (0.25, 0.75),
        kind: Default::default(),
        state: Default::default(),
        art: None,
        animation: Default::default(),
        sound: None,
        opaque: Default::default(),
    }
}

#[test]
fn door_commands_check_the_wall_and_invert() {
    let mut s = scene();
    assert_eq!(
        AddDoorCommand {
            door: door(1, 1),
            at: None
        }
        .apply(&mut s)
        .unwrap_err(),
        CommandError::UnknownWall(WallId(1))
    );
    AddWallCommand {
        wall: wall(1),
        at: None,
    }
    .apply(&mut s)
    .unwrap();
    let before = s.clone();
    let undo_add = AddDoorCommand {
        door: door(1, 1),
        at: None,
    }
    .apply(&mut s)
    .unwrap();
    let mut open = door(1, 1);
    open.state = DoorState::Open;
    let undo_set = SetDoorCommand { door: open }.apply(&mut s).unwrap();
    undo_set.apply(&mut s).unwrap();
    assert_eq!(s.doors, [door(1, 1)]);
    let mut off = door(1, 1);
    off.segment = 1;
    assert_eq!(
        SetDoorCommand { door: off }.apply(&mut s).unwrap_err(),
        CommandError::DoorOffWall(DoorId(1)),
        "the wall has one segment"
    );
    let undo_remove = RemoveDoorCommand { id: DoorId(1) }.apply(&mut s).unwrap();
    undo_remove.apply(&mut s).unwrap();
    undo_add.apply(&mut s).unwrap();
    assert_eq!(s, before);
}

#[test]
fn path_commands_check_and_invert() {
    let mut s = scene();
    let before = s.clone();
    let road = Path {
        id: PathId(1),
        layer: None,
        points: vec![Point::new(0.0, 0.0), Point::new(5.0, 0.0)],
        width: 1.5,
        texture: ContentHash::parse(&format!("sha256-{}", "9".repeat(64))).unwrap(),
        closed: false,
        smooth: true,
        fade: 0.3,
        opaque: Default::default(),
    };
    let undo_add = AddPathCommand {
        path: road.clone(),
        at: None,
    }
    .apply(&mut s)
    .unwrap();
    let mut wider = road.clone();
    wider.width = 3.0;
    let undo_set = SetPathCommand { path: wider }.apply(&mut s).unwrap();
    undo_set.apply(&mut s).unwrap();
    assert_eq!(s.paths[0], road);
    let mut dot = road.clone();
    dot.points.pop();
    assert_eq!(
        SetPathCommand { path: dot }.apply(&mut s).unwrap_err(),
        CommandError::DegeneratePath(PathId(1))
    );
    // Onto a layer that is there and not locked.
    let on = |layer| SetPathCommand {
        path: Path {
            layer: Some(layer),
            ..road.clone()
        },
    };
    let missing = LayerId(99);
    assert_eq!(
        on(missing).apply(&mut s).unwrap_err(),
        CommandError::UnknownLayer(missing)
    );
    let layer = s.layers[1].id;
    let undo_move = on(layer).apply(&mut s).unwrap();
    assert_eq!(
        RemoveLayerCommand { id: layer }.apply(&mut s).unwrap_err(),
        CommandError::LayerInUse(layer)
    );
    s.layers[1].locked = true;
    let locked = CommandError::LayerLocked(s.layers[1].name.clone());
    let remove = RemovePathCommand { id: PathId(1) };
    assert_eq!(remove.apply(&mut s).unwrap_err(), locked);
    let off = SetPathCommand { path: road.clone() };
    assert_eq!(off.apply(&mut s).unwrap_err(), locked);
    s.layers[1].locked = false;
    undo_move.apply(&mut s).unwrap();
    let undo_remove = RemovePathCommand { id: PathId(1) }.apply(&mut s).unwrap();
    undo_remove.apply(&mut s).unwrap();
    undo_add.apply(&mut s).unwrap();
    assert_eq!(s, before);
}

#[test]
fn resizing_crops_and_extends_terrain_and_undo_restores_it() {
    let mut s = scene();
    s.size = Point::new(4.0, 4.0);
    let mut terrain = Terrain::with_slots(s.size, 4);
    let corner = terrain.index(terrain.width - 1, terrain.height - 1);
    terrain.sample_mut(corner).copy_from_slice(&[0, 0, 0, 255]);
    let first = terrain.index(1, 1);
    terrain.sample_mut(first).copy_from_slice(&[0, 255, 0, 0]);
    s.terrain = Some(terrain);
    let before = s.clone();

    let undo = ResizeMapCommand::to(Point::new(2.0, 6.0))
        .apply(&mut s)
        .unwrap();
    assert_eq!(s.size, Point::new(2.0, 6.0));
    let t = s.terrain.as_ref().unwrap();
    assert_eq!(
        (t.width, t.height),
        (2 * t.samples_per_cell + 1, 6 * t.samples_per_cell + 1)
    );
    assert_eq!(
        t.sample(t.index(1, 1)),
        [0, 255, 0, 0],
        "kept at the top left"
    );
    assert_eq!(
        t.sample(t.index(0, t.height - 1)),
        [255, 0, 0, 0],
        "new rows: slot 1"
    );
    undo.apply(&mut s).unwrap();
    assert_eq!(s, before, "the cropped corner is back");

    for bad in [Point::new(0.0, 5.0), Point::new(5.0, MAX_MAP_CELLS + 1.0)] {
        assert_eq!(
            ResizeMapCommand::to(bad).apply(&mut s).unwrap_err(),
            CommandError::InvalidMapSize
        );
    }
}

#[test]
fn growing_at_the_left_and_top_moves_everything_and_undo_puts_it_back() {
    let mut s = scene();
    s.size = Point::new(4.0, 4.0);
    s.objects.push(object(2));
    s.fills.push(floor_fill(1, FLOOR));
    s.walls.push(wall(1));
    let mut terrain = Terrain::with_slots(s.size, 2);
    let painted = terrain.index(0, 0);
    terrain.sample_mut(painted).copy_from_slice(&[0, 255]);
    s.terrain = Some(terrain);
    let before = s.clone();

    // Two columns at the left, one row at the top.
    let undo = ResizeMapCommand::shifted(Point::new(6.0, 5.0), Point::new(2.0, 1.0))
        .apply(&mut s)
        .unwrap();
    assert_eq!(s.size, Point::new(6.0, 5.0));
    assert_eq!(s.objects[0].transform.position, Point::new(4.0, 2.0));
    assert_eq!(s.fills[0].polygon[0], Point::new(2.0, 1.0));
    assert_eq!(s.walls[0].points[1], Point::new(5.0, 1.0));
    let t = s.terrain.as_ref().unwrap();
    let spc = t.samples_per_cell;
    assert_eq!(
        t.sample(t.index(2 * spc, spc)),
        [0, 255],
        "the painted sample moved along"
    );
    assert_eq!(t.sample(t.index(0, 0)), [255, 0], "new cells: slot 1");
    undo.apply(&mut s).unwrap();
    assert_eq!(s, before);

    // Removing them again (negative offset) is the same as undo, apart from terrain.
    ResizeMapCommand::shifted(Point::new(6.0, 5.0), Point::new(2.0, 1.0))
        .apply(&mut s)
        .unwrap();
    ResizeMapCommand::shifted(Point::new(4.0, 4.0), Point::new(-2.0, -1.0))
        .apply(&mut s)
        .unwrap();
    assert_eq!(s.objects, before.objects);
    assert_eq!(s.walls, before.walls);
}

#[test]
fn map_content_moves_only_by_whole_cells_and_keeps_hex_rows_aligned() {
    let mut s = scene();
    for bad in [Point::new(0.5, 0.0), Point::new(f64::NAN, 0.0)] {
        assert_eq!(
            ResizeMapCommand::shifted(Point::new(30.0, 20.0), bad)
                .apply(&mut s)
                .unwrap_err(),
            CommandError::InvalidMapShift
        );
    }
    s.grid.kind = GridKind::HexRow;
    assert_eq!(
        ResizeMapCommand::shifted(Point::new(30.0, 21.0), Point::new(0.0, 1.0))
            .apply(&mut s)
            .unwrap_err(),
        CommandError::InvalidMapShift,
        "an odd row would put content between the hexes"
    );
    assert!(
        ResizeMapCommand::shifted(Point::new(31.0, 22.0), Point::new(1.0, 2.0))
            .apply(&mut s)
            .is_ok()
    );
}

#[test]
fn grid_changes_are_inverse() {
    let mut s = scene();
    let before = s.clone();
    let hex = Grid {
        kind: GridKind::HexRow,
        ..Grid::default()
    };
    let undo = SetGridCommand { grid: hex }.apply(&mut s).unwrap();
    assert_eq!(s.grid.kind, GridKind::HexRow);
    undo.apply(&mut s).unwrap();
    assert_eq!(s, before);
}

#[test]
fn layer_changes_are_inverse() {
    let mut s = scene();
    let before = s.clone();
    let mut hidden = s.layers[1].clone();
    hidden.visible = false;
    let undo = SetLayerCommand { layer: hidden }.apply(&mut s).unwrap();
    assert!(!s.layers[1].visible);
    undo.apply(&mut s).unwrap();
    assert_eq!(s, before);
}

#[test]
fn terrain_commands_are_inverse() {
    let mut s = scene();
    let undo_create = SetTerrainCommand {
        surface: Surface::Ground,
        terrain: Some(Terrain::with_slots(s.size, 4)),
    }
    .apply(&mut s)
    .unwrap();
    let created = s.clone();
    let texture = ContentHash::parse(&format!("sha256-{}", "c".repeat(64))).unwrap();
    let undo_slot = SetTerrainSlotCommand {
        surface: Surface::Ground,
        slot: 1,
        texture: Some(texture),
        scale: 2.0,
        color: None,
    }
    .apply(&mut s)
    .unwrap();
    let patch = WeightPatch {
        x: 0,
        y: 0,
        width: 1,
        height: 1,
        slots: 4,
        weights: vec![0, 255, 0, 0],
    };
    let undo_paint = PaintTerrainCommand {
        surface: Surface::Ground,
        patch,
    }
    .apply(&mut s)
    .unwrap();
    assert_eq!(s.terrain.as_ref().unwrap().sample(0), [0, 255, 0, 0]);
    undo_paint.apply(&mut s).unwrap();
    undo_slot.apply(&mut s).unwrap();
    assert_eq!(s, created);
    undo_create.apply(&mut s).unwrap();
    assert!(s.terrain.is_none());
    let outside = WeightPatch {
        x: 0,
        y: 0,
        width: 1,
        height: 1,
        slots: 4,
        weights: vec![0; 4],
    };
    assert_eq!(
        PaintTerrainCommand {
            surface: Surface::Ground,
            patch: outside
        }
        .apply(&mut s)
        .unwrap_err(),
        CommandError::TerrainMismatch
    );
}

#[test]
fn paint_sheets_come_and_go_and_block_removing_their_layer() {
    let mut s = scene();
    let layer = s.layers[0].id;
    let id = PaintId(5);
    let sheet = Paint {
        id,
        layer,
        above: None,
        terrain: Terrain::transparent(s.size),
    };
    let undo = SetPaintCommand {
        id,
        paint: Some(sheet),
        at: None,
    }
    .apply(&mut s)
    .unwrap();
    let paint = Surface::Paint(id);
    assert!(s.terrain.is_none(), "the ground is untouched");
    assert_eq!(s.surface(paint).unwrap().sample(0), [0], "transparent");
    PaintTerrainCommand {
        surface: paint,
        patch: WeightPatch {
            x: 0,
            y: 0,
            width: 1,
            height: 1,
            slots: 1,
            weights: vec![200],
        },
    }
    .apply(&mut s)
    .unwrap();
    assert_eq!(s.paint(id).unwrap().terrain.sample(0), [200]);
    assert_eq!(
        RemoveLayerCommand { id: layer }.apply(&mut s).unwrap_err(),
        CommandError::LayerInUse(layer)
    );
    // On a locked layer it can neither be painted nor removed.
    s.layers[0].locked = true;
    let name = s.layers[0].name.clone();
    let locked = Err(CommandError::LayerLocked(name));
    let patch = s.paint(id).unwrap().terrain.clone();
    let set = SetTerrainCommand {
        surface: paint,
        terrain: Some(patch),
    };
    assert_eq!(set.apply(&mut s).map(|_| ()), locked);
    let remove = SetPaintCommand {
        id,
        paint: None,
        at: None,
    };
    assert_eq!(remove.apply(&mut s).map(|_| ()), locked);
    s.layers[0].locked = false;
    // Growing the map keeps paint transparent where it is new.
    let size = Point::new(s.size.x + 2.0, s.size.y);
    let undo_resize = ResizeMapCommand::to(size).apply(&mut s).unwrap();
    let t = &s.paint(id).unwrap().terrain;
    assert_eq!(t.sample(t.index(t.width - 1, 0)), [0]);
    undo_resize.apply(&mut s).unwrap();
    // A sheet's splat map is replaced in place, never removed by it.
    assert_eq!(
        SetTerrainCommand {
            surface: paint,
            terrain: None,
        }
        .apply(&mut s)
        .unwrap_err(),
        CommandError::TerrainMismatch
    );
    undo.apply(&mut s).unwrap();
    assert!(s.paints.is_empty());
    assert_eq!(
        SetPaintCommand {
            id,
            paint: Some(Paint {
                id,
                layer: LayerId(999),
                above: None,
                terrain: Terrain::transparent(s.size),
            }),
            at: None,
        }
        .apply(&mut s)
        .unwrap_err(),
        CommandError::UnknownLayer(LayerId(999))
    );
}

#[test]
fn note_commands_are_inverse() {
    let mut s = scene();
    let before = s.clone();
    let note = Note {
        id: NoteId(1),
        key: "1".into(),
        position: Point::new(3.0, 3.0),
        title: "Shrine".into(),
        read_aloud: String::new(),
        gm_notes: String::new(),
        levels: Vec::new(),
        opaque: Default::default(),
    };
    let undo_add = AddNoteCommand {
        note: note.clone(),
        at: None,
    }
    .apply(&mut s)
    .unwrap();
    let mut renamed = note.clone();
    renamed.title = "Flooded Shrine".into();
    let undo_set = SetNoteCommand { note: renamed }.apply(&mut s).unwrap();
    assert_eq!(s.notes[0].title, "Flooded Shrine");
    undo_set.apply(&mut s).unwrap();
    let undo_remove = RemoveNoteCommand { id: NoteId(1) }.apply(&mut s).unwrap();
    undo_remove.apply(&mut s).unwrap();
    assert_eq!(s.notes, [note]);
    undo_add.apply(&mut s).unwrap();
    assert_eq!(s, before);
}

#[test]
fn light_commands_are_inverse() {
    let mut s = scene();
    let before = s.clone();
    let torch = Light::torch(LightId(1), Point::new(2.0, 2.0));
    let undo_add = AddLightCommand {
        light: torch.clone(),
        at: None,
    }
    .apply(&mut s)
    .unwrap();
    assert_eq!(
        AddLightCommand {
            light: torch.clone(),
            at: None
        }
        .apply(&mut s)
        .unwrap_err(),
        CommandError::DuplicateLight(LightId(1))
    );
    let mut off = torch.clone();
    off.on = false;
    let undo_set = SetLightCommand { light: off }.apply(&mut s).unwrap();
    assert!(!s.lights[0].on);
    undo_set.apply(&mut s).unwrap();
    let undo_remove = RemoveLightCommand { id: LightId(1) }.apply(&mut s).unwrap();
    undo_remove.apply(&mut s).unwrap();
    assert_eq!(s.lights, [torch]);
    undo_add.apply(&mut s).unwrap();
    assert_eq!(s, before);
}

#[test]
fn wall_commands_are_inverse() {
    let mut s = scene();
    let before = s.clone();
    let undo_add = AddWallCommand {
        wall: wall(1),
        at: None,
    }
    .apply(&mut s)
    .unwrap();
    let added = s.clone();
    let mut moved = wall(1);
    moved.points.push(Point::new(3.0, 3.0));
    let undo_set = SetWallCommand { wall: moved }.apply(&mut s).unwrap();
    assert_eq!(s.walls[0].points.len(), 3);
    undo_set.apply(&mut s).unwrap();
    assert_eq!(s, added);
    let undo_remove = RemoveWallCommand { id: WallId(1) }.apply(&mut s).unwrap();
    undo_remove.apply(&mut s).unwrap();
    assert_eq!(s, added);
    undo_add.apply(&mut s).unwrap();
    assert_eq!(s, before);
}

#[test]
fn walls_need_two_points_and_a_new_id() {
    let mut s = scene();
    AddWallCommand {
        wall: wall(1),
        at: None,
    }
    .apply(&mut s)
    .unwrap();
    let again = AddWallCommand {
        wall: wall(1),
        at: None,
    };
    assert_eq!(
        again.apply(&mut s).unwrap_err(),
        CommandError::DuplicateWall(WallId(1))
    );
    let mut dot = wall(2);
    dot.points.pop();
    let degenerate = AddWallCommand {
        wall: dot,
        at: None,
    };
    assert_eq!(
        degenerate.apply(&mut s).unwrap_err(),
        CommandError::DegenerateWall(WallId(2))
    );
}

#[test]
fn add_and_remove_fill_are_inverse() {
    let mut s = scene();
    AddFillCommand {
        fill: floor_fill(1, FLOOR),
        at: None,
    }
    .apply(&mut s)
    .unwrap();
    let before = s.clone();
    let inverse = AddFillCommand {
        fill: floor_fill(2, FLOOR),
        at: Some(0),
    }
    .apply(&mut s)
    .unwrap();
    assert_eq!(s.fills[0].id, FillId(2), "inserted at the bottom");
    inverse.apply(&mut s).unwrap();
    assert_eq!(s, before);
    let undo = RemoveFillCommand { id: FillId(1) }.apply(&mut s).unwrap();
    assert!(s.fills.is_empty());
    undo.apply(&mut s).unwrap();
    assert_eq!(s, before);
}

#[test]
fn fills_need_three_points_and_go_on_any_layer() {
    let mut s = scene();
    let on_objects = AddFillCommand {
        fill: floor_fill(1, OBJECTS),
        at: None,
    };
    on_objects.apply(&mut s).unwrap();
    s.fills.clear();
    let mut line = floor_fill(2, FLOOR);
    line.polygon.pop();
    let degenerate = AddFillCommand {
        fill: line,
        at: None,
    };
    assert_eq!(
        degenerate.apply(&mut s).unwrap_err(),
        CommandError::DegenerateFill(FillId(2))
    );
    assert!(s.fills.is_empty());
}

#[test]
fn set_fill_replaces_and_restores() {
    let mut s = scene();
    AddFillCommand {
        fill: floor_fill(1, FLOOR),
        at: None,
    }
    .apply(&mut s)
    .unwrap();
    let before = s.clone();
    let mut changed = floor_fill(1, FLOOR);
    changed.scale = 2.0;
    let undo = SetFillCommand { fill: changed }.apply(&mut s).unwrap();
    assert_eq!(s.fills[0].scale, 2.0);
    undo.apply(&mut s).unwrap();
    assert_eq!(s, before);
    let moved = SetFillCommand {
        fill: floor_fill(1, OBJECTS),
    };
    moved.apply(&mut s).unwrap();
    assert_eq!(s.fills[0].layer, OBJECTS, "to another layer");
}

#[test]
fn layers_are_added_moved_and_removed_when_empty() {
    let mut s = scene();
    let before = s.clone();
    let roofs = Layer::new(LayerId(7), "Roofs", LayerKind::Overhead);
    let undo_add = AddLayerCommand {
        layer: roofs,
        at: 99,
    }
    .apply(&mut s)
    .unwrap();
    assert_eq!(s.layers.last().unwrap().id, LayerId(7), "on top");
    let undo_move = MoveLayerCommand {
        id: LayerId(7),
        to: 0,
    }
    .apply(&mut s)
    .unwrap();
    assert_eq!(s.layers[0].id, LayerId(7));
    undo_move.apply(&mut s).unwrap();
    assert_eq!(s.layers.last().unwrap().id, LayerId(7));
    PlaceObjectCommand::on_top(PlacedObject {
        layer: LayerId(7),
        ..object(1)
    })
    .apply(&mut s)
    .unwrap();
    assert_eq!(
        RemoveLayerCommand { id: LayerId(7) }
            .apply(&mut s)
            .unwrap_err(),
        CommandError::LayerInUse(LayerId(7))
    );
    s.objects.clear();
    undo_add.apply(&mut s).unwrap();
    assert_eq!(s, before);
}

#[test]
fn place_then_inverse_restores_scene() {
    let mut s = scene();
    let before = s.clone();
    let inverse = PlaceObjectCommand::on_top(object(7)).apply(&mut s).unwrap();
    assert_eq!(s.objects, [object(7)]);
    inverse.apply(&mut s).unwrap();
    assert_eq!(s, before);
}

#[test]
fn remove_and_undo_keeps_draw_order() {
    let mut s = scene();
    for id in 1..=3 {
        PlaceObjectCommand::on_top(object(id))
            .apply(&mut s)
            .unwrap();
    }
    let before = s.clone();
    let inverse = RemoveObjectCommand { id: ObjectId(2) }
        .apply(&mut s)
        .unwrap();
    assert_eq!(s.objects.iter().map(|o| o.id.0).collect::<Vec<_>>(), [1, 3]);
    inverse.apply(&mut s).unwrap();
    assert_eq!(s, before);
}

#[test]
fn transform_inverse_restores_previous_transform() {
    let mut s = scene();
    PlaceObjectCommand::on_top(object(1)).apply(&mut s).unwrap();
    let before = s.clone();
    let mut moved = Transform::at(Point::new(9.5, 4.0));
    moved.rotation = 90.0;
    let inverse = TransformObjectCommand {
        id: ObjectId(1),
        transform: moved,
    }
    .apply(&mut s)
    .unwrap();
    assert_eq!(s.objects[0].transform, moved);
    inverse.apply(&mut s).unwrap();
    assert_eq!(s, before);
}

#[test]
fn invalid_commands_leave_the_scene_unchanged() {
    let mut s = scene();
    PlaceObjectCommand::on_top(object(1)).apply(&mut s).unwrap();
    let before = s.clone();
    let unknown_layer = PlacedObject {
        layer: LayerId(99),
        ..object(3)
    };
    let cases: Vec<(Box<dyn Command>, CommandError)> = vec![
        (
            Box::new(PlaceObjectCommand::on_top(object(1))),
            CommandError::DuplicateObject(ObjectId(1)),
        ),
        (
            Box::new(PlaceObjectCommand::on_top(unknown_layer)),
            CommandError::UnknownLayer(LayerId(99)),
        ),
        (
            Box::new(RemoveObjectCommand { id: ObjectId(42) }),
            CommandError::UnknownObject(ObjectId(42)),
        ),
    ];
    for (command, expected) in cases {
        assert_eq!(command.apply(&mut s).unwrap_err(), expected, "{command:?}");
        assert_eq!(s, before);
    }
}

#[test]
fn composite_is_one_step_and_all_or_nothing() {
    let mut s = scene();
    PlaceObjectCommand::on_top(object(1)).apply(&mut s).unwrap();
    PlaceObjectCommand::on_top(object(2)).apply(&mut s).unwrap();
    let before = s.clone();

    let both = CompositeCommand {
        label: "remove objects",
        commands: vec![
            Box::new(RemoveObjectCommand { id: ObjectId(2) }),
            Box::new(RemoveObjectCommand { id: ObjectId(1) }),
        ],
    };
    let inverse = both.apply(&mut s).unwrap();
    assert!(s.objects.is_empty());
    assert_eq!(inverse.label(), "remove objects");
    inverse.apply(&mut s).unwrap();
    assert_eq!(
        s, before,
        "undo restores both, in their original draw order"
    );

    let failing = CompositeCommand {
        label: "x",
        commands: vec![
            Box::new(RemoveObjectCommand { id: ObjectId(1) }),
            Box::new(RemoveObjectCommand { id: ObjectId(9) }),
        ],
    };
    assert_eq!(
        failing.apply(&mut s).unwrap_err(),
        CommandError::UnknownObject(ObjectId(9))
    );
    assert_eq!(
        s, before,
        "a failing part reverts the parts already applied"
    );
}

#[test]
fn appearance_change_is_undoable() {
    let mut s = scene();
    PlaceObjectCommand::on_top(object(1)).apply(&mut s).unwrap();
    let before = s.clone();
    let green = Appearance {
        tint: None,
        mask_color: Some(Color::rgb(0x3a, 0x5f, 0x2b)),
    };
    let inverse = SetAppearanceCommand {
        id: ObjectId(1),
        appearance: green,
    }
    .apply(&mut s)
    .unwrap();
    assert_eq!(s.objects[0].appearance, green);
    inverse.apply(&mut s).unwrap();
    assert_eq!(s, before);
}

#[test]
fn content_hash_validation() {
    assert!(ContentHash::parse(&format!("sha256-{}", "0f".repeat(32))).is_some());
    assert!(ContentHash::parse("sha256-xyz").is_none());
    assert!(ContentHash::parse(&format!("md5-{}", "0".repeat(64))).is_none());
    assert!(ContentHash::parse(&format!("sha256-{}", "A".repeat(64))).is_none());
}

#[test]
fn renaming_the_map_is_undone_to_the_old_name() {
    let mut s = scene();
    let old = s.name.clone();
    let undo = RenameMapCommand { name: "New".into() }
        .apply(&mut s)
        .unwrap();
    assert_eq!(s.name, "New");
    undo.apply(&mut s).unwrap();
    assert_eq!(s.name, old);
}

#[test]
fn a_locked_layer_refuses_changes_to_what_is_on_it() {
    let mut s = scene();
    let (floor, objects) = (s.layers[0].id, s.layers[1].id);
    let apply = |s: &mut Scene, c: &dyn Command| c.apply(s).map(|_| ());
    let on = |id, layer| PlacedObject {
        layer,
        ..object(id)
    };
    apply(&mut s, &PlaceObjectCommand::on_top(on(1, objects))).unwrap();
    let fill = floor_fill(2, objects);
    let add = AddFillCommand {
        fill: fill.clone(),
        at: None,
    };
    apply(&mut s, &add).unwrap();
    let free = floor_fill(3, floor);
    let add = AddFillCommand {
        fill: free.clone(),
        at: None,
    };
    apply(&mut s, &add).unwrap();
    s.layers[1].locked = true;
    let before = s.clone();
    let id = ObjectId(1);
    let commands: Vec<Box<dyn Command>> = vec![
        Box::new(PlaceObjectCommand::on_top(on(9, objects))),
        Box::new(RemoveObjectCommand { id }),
        Box::new(TransformObjectCommand {
            id,
            transform: Transform::at(Point::new(5.0, 5.0)),
        }),
        Box::new(SetAppearanceCommand {
            id,
            appearance: Default::default(),
        }),
        Box::new(AddFillCommand {
            fill: floor_fill(9, objects),
            at: None,
        }),
        Box::new(RemoveFillCommand { id: fill.id }),
        // Off the locked layer, and onto it.
        Box::new(SetFillCommand {
            fill: Fill {
                layer: floor,
                ..fill
            },
        }),
        Box::new(SetFillCommand {
            fill: Fill {
                layer: objects,
                ..free
            },
        }),
        Box::new(RemoveLayerCommand { id: objects }),
    ];
    let name = s.layers[1].name.clone();
    for c in &commands {
        assert_eq!(
            c.apply(&mut s).unwrap_err(),
            CommandError::LayerLocked(name.clone()),
            "{c:?}"
        );
        assert_eq!(s, before);
    }
    assert_eq!(s.editable_objects().count(), 0);
    assert_eq!(s.visible_objects().count(), 1);
    assert_eq!(s.editable_fills().count(), 1);
}

#[test]
fn liquids_on_a_locked_layer_stay_while_others_change() {
    let mut s = scene();
    let layer = s.layers[1].id;
    let pond = |id, layer| Fluid {
        id: FluidId(id),
        layer,
        kind: FluidKind::Water,
        polygon: vec![
            Point::new(0.0, 0.0),
            Point::new(2.0, 0.0),
            Point::new(2.0, 2.0),
        ],
        holes: Vec::new(),
        depth: 1.0,
        flow: None,
        gameplay: Vec::new(),
        opaque: Default::default(),
    };
    let set = |fluids: Vec<Fluid>| SetFluidsCommand { fluids };
    let (ground, on_layer) = (pond(1, None), pond(2, Some(layer)));
    set(vec![ground.clone(), on_layer.clone()])
        .apply(&mut s)
        .unwrap();
    s.layers[1].locked = true;
    let locked = CommandError::LayerLocked(s.layers[1].name.clone());
    assert_eq!(
        set(vec![ground.clone()]).apply(&mut s).unwrap_err(),
        locked,
        "taken away"
    );
    set(vec![on_layer]).apply(&mut s).unwrap();
    assert_eq!(s.fluids.len(), 1, "the ground's may go");
    let lost = pond(3, Some(LayerId(99)));
    assert_eq!(
        set(vec![lost]).apply(&mut s).unwrap_err(),
        CommandError::UnknownLayer(LayerId(99))
    );
}
