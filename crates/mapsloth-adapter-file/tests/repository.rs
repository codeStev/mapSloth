//! `FileSceneRepository` against real files: lossless through the domain,
//! domain round trips, edits keep unmodeled data, and error mapping.

use std::path::Path;

use mapsloth_adapter_file::FileSceneRepository;
use mapsloth_application::{
    editor::SceneEditor,
    ports::{RepositoryError, SceneRepository},
    testing,
};
use mapsloth_domain::{
    color::Color,
    command::PlaceObjectCommand,
    door::{Door, DoorSound, DoorState, Hinge, SwingSide},
    geometry::{Point, Rect, Transform},
    id::{LayerId, ObjectId, PaintId, SceneId, WallId},
    light::{Light, LightAnimation, LightAnimationKind},
    portal::Target,
    scene::{ContentHash, Grid, Layer, LayerKind, PlacedObject, Scene},
    terrain::{Paint, Terrain},
    wall::{Block, Blocking, OneWay, Proximity, ProximityMode, Wall},
};
use serde_json::Value;
use sloth_format::{
    MapDocument, read_map_file,
    testing::{SUNKEN_TEMPLE, normalize},
    write_map_file,
};

const FIXTURE: &str = SUNKEN_TEMPLE;

fn fixture_file(dir: &Path) -> std::path::PathBuf {
    let path = dir.join("temple.slothmap");
    let doc: MapDocument = serde_json::from_str(FIXTURE).unwrap();
    write_map_file(&path, &doc).unwrap();
    path
}

fn file_json(path: &Path) -> Value {
    normalize(serde_json::to_value(read_map_file(path).unwrap()).unwrap())
}

#[test]
fn load_and_save_through_the_domain_loses_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = fixture_file(dir.path());
    let repo = FileSceneRepository;

    let scene = repo.load(&path).unwrap();
    assert_eq!(scene.name, "Sunken Temple");
    assert_eq!(scene.objects.len(), 2);
    assert_eq!(scene.layers[2].kind, LayerKind::Overhead);

    let out = dir.path().join("saved.slothmap");
    repo.save(&scene, &out).unwrap();
    assert_eq!(
        file_json(&out),
        normalize(serde_json::from_str(FIXTURE).unwrap())
    );
}

#[test]
fn scene_created_in_mapsloth_round_trips() {
    let objects = LayerId(0x22);
    let mut scene = Scene::new(
        SceneId(0x11),
        "New map",
        Grid::default(),
        Point::new(30.0, 20.0),
        vec![
            Layer::new(LayerId(0x21), "Floor", LayerKind::Raster),
            Layer::new(objects, "Objects", LayerKind::Objects),
        ],
    );
    let mut transform = Transform::at(Point::new(4.5, 7.25));
    transform.rotation = 45.0;
    scene.objects.push(PlacedObject {
        id: ObjectId(0x31),
        layer: objects,
        asset: ContentHash::parse(&format!("sha256-{}", "ab".repeat(32))).unwrap(),
        transform,
        appearance: Default::default(),
        clip: None,
        opaque: Default::default(),
    });
    // A broken piece keeps its outline.
    let mut piece = scene.objects[0].clone();
    piece.id = ObjectId(0x32);
    piece.clip = Some(vec![
        Point::new(0.0, 0.0),
        Point::new(0.5, 0.1),
        Point::new(0.25, 0.75),
    ]);
    scene.objects.push(piece);
    // A wall drawn thinner than its texture.
    scene.walls.push(Wall {
        id: WallId(0x41),
        points: vec![Point::new(1.0, 1.0), Point::new(4.0, 1.0)],
        blocks: Blocking::WALL,
        levels: Vec::new(),
        style: Some(ContentHash::parse(&format!("sha256-{}", "ef".repeat(32))).unwrap()),
        thickness: Some(0.3),
        shadow: false,
        one_way: None,
        proximity: None,
        opaque: Default::default(),
    });

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("new.slothmap");
    let repo = FileSceneRepository;
    repo.save(&scene, &path).unwrap();
    assert_eq!(repo.load(&path).unwrap(), scene);
    assert_eq!(
        read_map_file(&path).unwrap().schema_version,
        sloth_format::SCHEMA_VERSION
    );
}

#[test]
fn editing_keeps_data_the_domain_does_not_model() {
    let dir = tempfile::tempdir().unwrap();
    let path = fixture_file(dir.path());
    let repo = FileSceneRepository;

    let mut editor = SceneEditor::new(repo.load(&path).unwrap());
    let layer = editor.scene().layers[1].id;
    let placed = PlacedObject {
        id: ObjectId(0x99),
        layer,
        asset: ContentHash::parse(&format!("sha256-{}", "cd".repeat(32))).unwrap(),
        transform: Transform::at(Point::new(20.0, 15.0)),
        appearance: Default::default(),
        clip: None,
        opaque: Default::default(),
    };
    editor.execute(&PlaceObjectCommand::on_top(placed)).unwrap();
    repo.save(editor.scene(), &path).unwrap();

    let saved = file_json(&path);
    let original = normalize(serde_json::from_str(FIXTURE).unwrap());
    for key in [
        "walls",
        "doors",
        "lights",
        "extensions",
        "assetRefs",
        "com.example.topLevelFuture",
    ] {
        assert_eq!(saved[key], original[key], "{key} must survive an edit");
    }
    assert_eq!(saved["objects"].as_array().unwrap().len(), 3);
    assert_eq!(
        saved["objects"][0]["colorMask"],
        original["objects"][0]["colorMask"]
    );
}

#[test]
fn appearance_is_read_and_written() {
    let dir = tempfile::tempdir().unwrap();
    let path = fixture_file(dir.path());
    let repo = FileSceneRepository;
    let mut scene = repo.load(&path).unwrap();
    let first = &mut scene.objects[0];
    assert_eq!(
        first.appearance.mask_color,
        Color::from_hex("#3a5f2b"),
        "colorMask.primary from the file"
    );
    assert_eq!(first.appearance.tint, Color::from_hex("#ffffff"));

    first.appearance.mask_color = Color::from_hex("#a33b3b");
    first.appearance.tint = None;
    repo.save(&scene, &path).unwrap();
    let saved = file_json(&path);
    assert_eq!(saved["objects"][0]["colorMask"]["primary"], "#a33b3b");
    assert!(
        saved["objects"][0].get("tint").is_none(),
        "removed tint is not written"
    );
    assert_eq!(repo.load(&path).unwrap(), scene);
}

#[test]
fn errors_are_mapped() {
    let dir = tempfile::tempdir().unwrap();
    let repo = FileSceneRepository;
    assert_eq!(
        repo.load(&dir.path().join("missing.slothmap")).unwrap_err(),
        RepositoryError::NotFound
    );

    let broken = dir.path().join("broken.slothmap");
    std::fs::write(&broken, b"not a zip").unwrap();
    assert!(matches!(
        repo.load(&broken).unwrap_err(),
        RepositoryError::Invalid(_)
    ));

    let newer = dir.path().join("newer.slothmap");
    let doc: MapDocument =
        serde_json::from_str(&FIXTURE.replace("\"1.2.0\"", "\"2.0.0\"")).unwrap();
    write_map_file(&newer, &doc).unwrap();
    assert_eq!(
        repo.load(&newer).unwrap_err(),
        RepositoryError::UnsupportedVersion("2.0.0".into())
    );

    let bad_hash = dir.path().join("bad-hash.slothmap");
    let doc: MapDocument =
        serde_json::from_str(&FIXTURE.replacen("sha256-1111", "sha256-zzzz", 2)).unwrap();
    write_map_file(&bad_hash, &doc).unwrap();
    assert!(
        matches!(repo.load(&bad_hash).unwrap_err(), RepositoryError::Invalid(e) if e.contains("asset hash"))
    );

    // A map this large would run the editor out of memory.
    let huge = dir.path().join("huge.slothmap");
    let mut doc: MapDocument = serde_json::from_str(FIXTURE).unwrap();
    doc.bounds.width = 1e9;
    write_map_file(&huge, &doc).unwrap();
    assert!(
        matches!(repo.load(&huge).unwrap_err(), RepositoryError::Invalid(e) if e.contains("1 to 1000"))
    );
}

#[test]
fn darkness_round_trips_next_to_the_ambient_color() {
    let dir = tempfile::tempdir().unwrap();
    let repo = FileSceneRepository;
    let path = dir.path().join("night.slothmap");
    let mut doc: MapDocument = serde_json::from_str(FIXTURE).unwrap();
    doc.extra.insert(
        "ambient".into(),
        serde_json::json!({ "darkness": 0.7, "color": "#102030" }),
    );
    write_map_file(&path, &doc).unwrap();
    let scene = repo.load(&path).unwrap();
    assert_eq!(scene.darkness, 0.7);
    repo.save(&scene, &path).unwrap();
    let saved = file_json(&path);
    assert_eq!(saved["ambient"]["darkness"], 0.7);
    assert_eq!(saved["ambient"]["color"], "#102030", "the color is kept");
    assert_eq!(repo.load(&path).unwrap(), scene);
}

#[test]
fn fills_round_trip_with_unknown_fields() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fills.slothmap");
    let mut doc: MapDocument = serde_json::from_str(FIXTURE).unwrap();
    let fill: sloth_format::FillDto = serde_json::from_value(serde_json::json!({
        "id": "0d8e2a10-0000-4000-8000-0000000000f1",
        "layer": "0d8e2a10-0000-4000-8000-000000000001",
        "polygon": [[0, 0], [6, 0], [6, 4], [0, 4]],
        "texture": format!("sha256-{}", "c".repeat(64)),
        "scale": 0.5,
        "tint": "#d0c0a0",
        "holes": [[[1, 1], [2, 1], [2, 2]]]
    }))
    .unwrap();
    doc.fills.push(fill);
    write_map_file(&path, &doc).unwrap();

    let repo = FileSceneRepository;
    let scene = repo.load(&path).unwrap();
    let f = &scene.fills[0];
    assert_eq!(f.polygon.len(), 4);
    assert_eq!(f.scale, 0.5);
    assert_eq!(f.tint, Color::from_hex("#d0c0a0"));

    repo.save(&scene, &path).unwrap();
    let saved = file_json(&path);
    assert_eq!(saved["fills"][0]["holes"][0][2][0], 2.0, "holes kept");
    assert_eq!(saved["fills"][0]["tint"], "#d0c0a0");
    assert_eq!(repo.load(&path).unwrap(), scene);
}

#[test]
fn walls_are_typed_and_keep_unknown_fields() {
    let dir = tempfile::tempdir().unwrap();
    let path = fixture_file(dir.path());
    let repo = FileSceneRepository;
    let mut scene = repo.load(&path).unwrap();
    let wall = &mut scene.walls[0];
    assert_eq!(wall.points.len(), 3);
    assert_eq!(wall.blocks.sound, Block::Limited, "from the file");
    wall.points.push(Point::new(8.0, 12.0));
    repo.save(&scene, &path).unwrap();
    let saved = file_json(&path);
    assert_eq!(saved["walls"][0]["points"][3][1], 12.0);
    assert_eq!(saved["walls"][0]["height"][1], 10.0, "unknown fields kept");
    assert_eq!(saved["walls"][0]["oneWay"], "left");
    assert_eq!(saved["walls"][0]["blocks"]["sound"], "limited");
    assert_eq!(repo.load(&path).unwrap(), scene);
}

#[test]
fn one_way_and_proximity_walls_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let path = fixture_file(dir.path());
    let repo = FileSceneRepository;
    let mut scene = repo.load(&path).unwrap();
    assert_eq!(scene.walls[0].one_way, Some(OneWay::Left), "from the file");
    scene.walls[0].one_way = Some(OneWay::Right);
    scene.walls[0].proximity = Some(Proximity {
        mode: ProximityMode::Near,
        distance: 2.5,
    });
    repo.save(&scene, &path).unwrap();
    let saved = file_json(&path);
    assert_eq!(saved["walls"][0]["oneWay"], "right");
    assert_eq!(saved["walls"][0]["proximity"]["mode"], "near");
    assert_eq!(saved["walls"][0]["proximity"]["distance"], 2.5);
    assert_eq!(repo.load(&path).unwrap(), scene);
}

#[test]
fn wall_styles_round_trip_and_unknown_ones_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let path = fixture_file(dir.path());
    let repo = FileSceneRepository;
    let mut scene = repo.load(&path).unwrap();
    let stone = ContentHash::parse(&format!("sha256-{}", "5".repeat(64))).unwrap();
    scene.walls[0].style = Some(stone.clone());
    repo.save(&scene, &path).unwrap();
    assert!(file_json(&path)["walls"][0].get("shadow").is_none());
    scene.walls[0].shadow = true;
    repo.save(&scene, &path).unwrap();
    assert_eq!(file_json(&path)["walls"][0]["shadow"], true);
    assert!(repo.load(&path).unwrap().walls[0].shadow);
    assert_eq!(file_json(&path)["walls"][0]["style"], stone.as_str());
    assert_eq!(repo.load(&path).unwrap().walls[0].style, Some(stone));
    // A style a later version writes that isn't a texture hash survives.
    let mut doc: MapDocument = serde_json::from_str(FIXTURE).unwrap();
    doc.walls[0].style = Some("style:castle".into());
    write_map_file(&path, &doc).unwrap();
    let scene = repo.load(&path).unwrap();
    assert_eq!(scene.walls[0].style, None);
    repo.save(&scene, &path).unwrap();
    assert_eq!(file_json(&path)["walls"][0]["style"], "style:castle");
}

#[test]
fn doors_are_typed_and_keep_unknown_fields() {
    let dir = tempfile::tempdir().unwrap();
    let path = fixture_file(dir.path());
    let repo = FileSceneRepository;
    let mut scene = repo.load(&path).unwrap();
    let door = &mut scene.doors[0];
    assert_eq!(door.span, (0.3, 0.7));
    assert_eq!(door.wall, scene.walls[0].id);
    assert_eq!(
        (door.animation.hinge, door.animation.side),
        (Hinge::Start, SwingSide::Left)
    );
    door.animation.hinge = Hinge::End;
    door.sound = Some(DoorSound::WoodCreaky);
    scene.doors[0].state = DoorState::Open;
    repo.save(&scene, &path).unwrap();
    let saved = file_json(&path);
    assert_eq!(saved["doors"][0]["state"], "open");
    assert_eq!(saved["doors"][0]["type"], "door");
    assert_eq!(
        saved["doors"][0]["swing"]["arc"], 90.0,
        "unknown fields kept"
    );
    assert_eq!(saved["doors"][0]["swing"]["hinge"], "end");
    assert_eq!(saved["doors"][0]["swing"]["side"], "left");
    assert_eq!(saved["doors"][0]["sounds"]["preset"], "woodCreaky");
    assert_eq!(repo.load(&path).unwrap(), scene);
}

#[test]
fn lights_are_typed_and_keep_unknown_fields() {
    let dir = tempfile::tempdir().unwrap();
    let path = fixture_file(dir.path());
    let repo = FileSceneRepository;
    let mut scene = repo.load(&path).unwrap();
    let light = &mut scene.lights[0];
    assert_eq!((light.bright, light.dim), (4.0, 8.0));
    assert_eq!(light.color, Color::from_hex("#ffb060").unwrap());
    light.on = false;
    light.dim = 10.0;
    repo.save(&scene, &path).unwrap();
    let saved = file_json(&path);
    assert_eq!(saved["lights"][0]["state"], "off");
    assert_eq!(saved["lights"][0]["dim"], 10.0);
    assert_eq!(saved["lights"][0]["animation"]["type"], "torch");
    assert_eq!(repo.load(&path).unwrap(), scene);
    // The animation is modelled: speed and intensity, Foundry's scale.
    let mut scene = repo.load(&path).unwrap();
    assert_eq!(
        scene.lights[0].animation,
        Some(LightAnimation {
            kind: LightAnimationKind::Torch,
            speed: 5,
            intensity: 5
        })
    );
    scene.lights[0].animation = Some(LightAnimation {
        kind: LightAnimationKind::Pulse,
        speed: 3,
        intensity: 8,
    });
    repo.save(&scene, &path).unwrap();
    let saved = file_json(&path);
    let a = &saved["lights"][0]["animation"];
    assert_eq!(
        (
            a["type"].as_str(),
            a["speed"].as_f64(),
            a["intensity"].as_f64()
        ),
        (Some("pulse"), Some(3.0), Some(8.0))
    );
    assert_eq!(repo.load(&path).unwrap(), scene);
}

#[test]
fn sounds_animations_and_sides_mapsloth_does_not_know_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("later.slothmap");
    let mut doc: MapDocument = serde_json::from_str(FIXTURE).unwrap();
    // What a later version or a Foundry module might write.
    doc.doors[0].extra.insert(
        "sounds".into(),
        serde_json::json!({ "preset": "dragonGate" }),
    );
    doc.lights[0].extra.insert(
        "animation".into(),
        serde_json::json!({ "type": "aurora", "speed": 4 }),
    );
    doc.walls[0]
        .extra
        .insert("oneWay".into(), serde_json::json!("both-but-odd"));
    doc.walls[0].extra.insert(
        "proximity".into(),
        serde_json::json!({ "mode": "sometimes", "distance": 2 }),
    );
    write_map_file(&path, &doc).unwrap();
    let repo = FileSceneRepository;
    let scene = repo.load(&path).unwrap();
    assert_eq!(scene.doors[0].sound, None, "unknown: the VTT's default");
    assert_eq!(scene.lights[0].animation, None);
    assert_eq!(
        (scene.walls[0].one_way, scene.walls[0].proximity),
        (None, None)
    );
    // Named, to be shown (ADR-0089).
    assert_eq!(
        scene.doors[0].opaque.unknown(Door::SOUND),
        Some("dragonGate")
    );
    assert_eq!(
        scene.lights[0].opaque.unknown(Light::ANIMATION),
        Some("aurora")
    );
    assert_eq!(
        scene.walls[0].opaque.unknown(Wall::ONE_WAY),
        Some("both-but-odd")
    );
    assert_eq!(
        scene.walls[0].opaque.unknown(Wall::PROXIMITY),
        Some("sometimes")
    );
    repo.save(&scene, &path).unwrap();
    let saved = file_json(&path);
    assert_eq!(saved["doors"][0]["sounds"]["preset"], "dragonGate");
    assert_eq!(saved["lights"][0]["animation"]["type"], "aurora");
    assert_eq!(saved["walls"][0]["oneWay"], "both-but-odd");
    assert_eq!(saved["walls"][0]["proximity"]["mode"], "sometimes");
    // Picking one in MapSloth replaces what it didn't know.
    let mut scene = repo.load(&path).unwrap();
    scene.doors[0].set_sound(Some(DoorSound::Metal));
    scene.lights[0].set_animation(Some(LightAnimation::new(LightAnimationKind::Pulse)));
    scene.walls[0].set_one_way(Some(OneWay::Right));
    repo.save(&scene, &path).unwrap();
    let saved = file_json(&path);
    assert_eq!(saved["doors"][0]["sounds"]["preset"], "metal");
    assert_eq!(saved["lights"][0]["animation"]["type"], "pulse");
    assert_eq!(saved["walls"][0]["oneWay"], "right");
    let again = repo.load(&path).unwrap();
    assert_eq!(again.doors[0].sound, Some(DoorSound::Metal));
    assert_eq!(again.lights[0].animation, scene.lights[0].animation);
    assert_eq!(again.walls[0].one_way, Some(OneWay::Right));
    assert_eq!(
        again.walls[0].opaque.unknown(Wall::PROXIMITY),
        Some("sometimes"),
        "not set: kept"
    );

    // Picked, then set back to none in the same session: none, not the old
    // value (it was still in memory).
    write_map_file(&path, &doc).unwrap();
    let mut scene = repo.load(&path).unwrap();
    scene.doors[0].set_sound(Some(DoorSound::Metal));
    scene.lights[0].set_animation(Some(LightAnimation::new(LightAnimationKind::Pulse)));
    scene.walls[0].set_one_way(Some(OneWay::Right));
    scene.walls[0].set_proximity(None);
    scene.doors[0].set_sound(None);
    scene.lights[0].set_animation(None);
    scene.walls[0].set_one_way(None);
    repo.save(&scene, &path).unwrap();
    let saved = file_json(&path);
    assert!(
        saved["doors"][0].get("sounds").is_none(),
        "{}",
        saved["doors"][0]
    );
    assert!(saved["lights"][0].get("animation").is_none());
    assert!(saved["walls"][0].get("oneWay").is_none());
    assert!(saved["walls"][0].get("proximity").is_none());
}

#[test]
fn notes_are_typed_and_keep_unknown_fields() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.slothmap");
    let mut doc: MapDocument = serde_json::from_str(FIXTURE).unwrap();
    let note: sloth_format::NoteDto = serde_json::from_value(serde_json::json!({
        "id": "0d8e2a10-0000-4000-8000-0000000000a1",
        "key": "12",
        "pos": [14, 7],
        "title": "Flooded Shrine",
        "readAloud": "Water laps at the steps.",
        "gmNotes": "The idol is a mimic.",
        "handouts": ["sha256-abc"]
    }))
    .unwrap();
    doc.notes.push(note);
    write_map_file(&path, &doc).unwrap();

    let repo = FileSceneRepository;
    let mut scene = repo.load(&path).unwrap();
    assert_eq!(scene.notes[0].key, "12");
    assert_eq!(scene.notes[0].gm_notes, "The idol is a mimic.");
    scene.notes[0].title = "Drowned Shrine".into();
    repo.save(&scene, &path).unwrap();
    let saved = file_json(&path);
    assert_eq!(saved["notes"][0]["title"], "Drowned Shrine");
    assert_eq!(saved["notes"][0]["readAloud"], "Water laps at the steps.");
    assert_eq!(
        saved["notes"][0]["handouts"][0], "sha256-abc",
        "unknown fields kept"
    );
    assert_eq!(repo.load(&path).unwrap(), scene);
}

#[test]
fn terrain_round_trips_with_its_weights() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("terrain.slothmap");
    let repo = FileSceneRepository;
    let mut scene = repo.load(&fixture_file(dir.path())).unwrap();
    // Six slots: more than the four of earlier versions.
    let mut terrain = Terrain::with_slots(scene.size, 6);
    terrain.slots[1] = ContentHash::parse(&format!("sha256-{}", "d".repeat(64)));
    terrain.slots[5] = ContentHash::parse(&format!("sha256-{}", "e".repeat(64)));
    terrain.scales[1] = 0.5;
    terrain.colors[3] = Some(Color::rgb(10, 20, 30));
    terrain
        .sample_mut(7)
        .copy_from_slice(&[0, 200, 0, 0, 0, 55]);
    scene.terrain = Some(terrain);
    repo.save(&scene, &path).unwrap();
    let saved = file_json(&path);
    assert_eq!(saved["terrain"]["samplesPerCell"], 4.0);
    assert!(saved["terrain"]["slots"][0].is_null());
    assert_eq!(saved["terrain"]["slots"].as_array().unwrap().len(), 6);
    assert_eq!(saved["terrain"]["colors"][3], "#0a141e");
    assert_eq!(repo.load(&path).unwrap(), scene);
}

#[test]
fn paint_sheets_round_trip_inside_their_layer() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("paint.slothmap");
    let repo = FileSceneRepository;
    let mut scene = repo.load(&fixture_file(dir.path())).unwrap();
    let layer = scene.layers.last().unwrap().id;
    let mut paint = Terrain::transparent(scene.size);
    paint.colors[0] = Some(Color::rgb(120, 0, 0));
    paint.sample_mut(3).copy_from_slice(&[180]);
    let above = scene.objects.first().map(|o| o.id);
    scene.paints.push(Paint {
        id: PaintId(77),
        layer,
        above,
        terrain: paint.clone(),
    });
    scene.paints.push(Paint {
        id: PaintId(78),
        layer,
        above: None,
        terrain: paint,
    });
    repo.save(&scene, &path).unwrap();
    let saved = file_json(&path);
    let layers = saved["layers"].as_array().unwrap();
    let sheets = layers.last().unwrap()["paints"].as_array().unwrap();
    assert_eq!(sheets.len(), 2);
    assert_eq!(sheets[0]["terrain"]["colors"][0], "#780000");
    assert_eq!(sheets[0].get("above").is_some(), above.is_some());
    assert!(sheets[1].get("above").is_none(), "under all its objects");
    assert!(
        layers[0].get("paints").is_none(),
        "only painted layers carry it"
    );
    assert_eq!(repo.load(&path).unwrap(), scene);
}

#[test]
fn fluids_round_trip_with_holes_flow_and_unknown_fields() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fluids.slothmap");
    let mut doc: MapDocument = serde_json::from_str(FIXTURE).unwrap();
    let fluid: sloth_format::FluidDto = serde_json::from_value(serde_json::json!({
        "id": "0d8e2a10-0000-4000-8000-0000000000b1",
        "polygon": [[0, 0], [8, 0], [8, 6], [0, 6]],
        "holes": [[[3, 2], [5, 2], [5, 4]]],
        "type": "quicksilver",
        "depth": 2.5,
        "flow": { "dir": [1, 0], "speed": 0.3, "turbulence": 2 },
        "gameplay": ["swim"],
        "level": 0
    }))
    .unwrap();
    doc.fluids.push(fluid);
    write_map_file(&path, &doc).unwrap();
    let repo = FileSceneRepository;
    let scene = repo.load(&path).unwrap();
    let f = &scene.fluids[0];
    assert_eq!(f.holes[0].len(), 3);
    assert_eq!(f.flow.as_ref().unwrap().speed, 0.3);
    repo.save(&scene, &path).unwrap();
    let saved = file_json(&path);
    assert_eq!(
        saved["fluids"][0]["type"], "quicksilver",
        "custom kinds keep their name"
    );
    assert_eq!(saved["fluids"][0]["level"], 0.0, "unknown fields kept");
    assert_eq!(
        saved["fluids"][0]["flow"]["turbulence"], 2.0,
        "unknown fields of the flow kept"
    );
    assert_eq!(repo.load(&path).unwrap(), scene);
}

#[test]
fn recovery_copies_are_stored_listed_loaded_and_removed() {
    use mapsloth_adapter_file::FileRecoveryStore;
    use mapsloth_application::ports::RecoveryStore;

    let dir = tempfile::tempdir().unwrap();
    let store = FileRecoveryStore::new(dir.path().join("recovery"));
    assert!(store.list().unwrap().is_empty(), "no directory yet");
    let scene = FileSceneRepository.load(&fixture_file(dir.path())).unwrap();
    store
        .store("00ff", Some(Path::new("/maps/temple.slothmap")), &scene)
        .unwrap();
    let found = store.list().unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].name, scene.name);
    assert_eq!(
        found[0].original.as_deref(),
        Some(Path::new("/maps/temple.slothmap"))
    );
    assert!(found[0].saved_at > 0);
    assert_eq!(store.load("00ff").unwrap(), scene);
    store.remove("00ff").unwrap();
    store.remove("00ff").unwrap();
    assert!(store.list().unwrap().is_empty());
    assert!(
        store.store("../evil", None, &scene).is_err(),
        "keys can't escape"
    );
}

#[test]
fn settings_round_trip_with_defaults_and_unknown_keys() {
    use mapsloth_adapter_file::FileSettingsStore;
    use mapsloth_application::settings::{Settings, SettingsStore};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config/settings.json");
    let store = FileSettingsStore::new(&path);
    assert_eq!(store.load().unwrap(), Settings::default(), "no file yet");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, r#"{"snapMode": 42, "fromTheFuture": [1]}"#).unwrap();
    let loaded = store.load().unwrap();
    assert_eq!(
        loaded.snap_mode,
        Settings::default().snap_mode,
        "out of range"
    );
    let mut changed = Settings {
        light_preview: false,
        levels_below: false,
        color: String::new(),
        ..loaded
    };
    changed.tools.insert(
        "mapsloth.door".into(),
        [("kind".to_string(), "2".to_string())].into(),
    );
    changed.layout.insert("leftDock".into(), "280".into());
    changed.links.insert(
        "foundry".into(),
        [("url".to_string(), "http://relay:3010".to_string())].into(),
    );
    store.save(&changed).unwrap();
    assert_eq!(store.load().unwrap(), changed);
    let raw = file_json_plain(&path);
    assert_eq!(raw["fromTheFuture"][0], 1, "unknown keys kept");
}

fn file_json_plain(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn paths_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("paths.slothmap");
    let mut doc: MapDocument = serde_json::from_str(FIXTURE).unwrap();
    let road: sloth_format::PathDto = serde_json::from_value(serde_json::json!({
        "id": "0d8e2a10-0000-4000-8000-0000000000c1",
        "points": [[0, 0], [5, 2], [9, 2]],
        "width": 1.5,
        "texture": format!("sha256-{}", "e".repeat(64)),
        "edgeStyle": "rough"
    }))
    .unwrap();
    doc.paths.push(road);
    write_map_file(&path, &doc).unwrap();
    let repo = FileSceneRepository;
    let scene = repo.load(&path).unwrap();
    assert!(scene.paths[0].smooth, "default");
    assert_eq!(scene.paths[0].fade, 0.3, "default");
    repo.save(&scene, &path).unwrap();
    assert_eq!(file_json(&path)["paths"][0]["edgeStyle"], "rough");
    assert!(file_json(&path)["paths"][0].get("layer").is_none());
    assert_eq!(repo.load(&path).unwrap(), scene);
    // On a layer (ADR-0123); one that isn't there leaves it on the ground.
    let mut scene = scene;
    let layer = scene.layers[1].id;
    scene.paths[0].layer = Some(layer);
    repo.save(&scene, &path).unwrap();
    assert_eq!(repo.load(&path).unwrap(), scene);
    doc.paths[0].layer = Some("0d8e2a10-0000-4000-8000-00000000dead".into());
    write_map_file(&path, &doc).unwrap();
    assert_eq!(repo.load(&path).unwrap().paths[0].layer, None);
}

#[test]
fn portals_round_trip_same_map_and_map_links() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("portals.slothmap");
    let mut doc: MapDocument = serde_json::from_str(FIXTURE).unwrap();
    for p in [
        serde_json::json!({
            "id": "0d8e2a10-0000-4000-8000-0000000000d1",
            "label": "Stairs down",
            "a": { "id": "0d8e2a10-0000-4000-8000-0000000000e1", "scene": "self",
                   "shape": { "rect": [10, 4, 1, 2] }, "facing": 90 },
            "b": { "id": "0d8e2a10-0000-4000-8000-0000000000e2", "scene": "self",
                   "shape": { "rect": [20, 4, 1, 1] }, "facing": 0 },
            "transmits": { "tokens": true, "sight": false },
            "trigger": "interact", "elevationChange": -10, "state": "active"
        }),
        serde_json::json!({
            "id": "0d8e2a10-0000-4000-8000-0000000000d2",
            "a": { "id": "0d8e2a10-0000-4000-8000-0000000000e3", "scene": "self",
                   "shape": { "rect": [0, 0, 1, 1] }, "glow": true },
            "b": { "scene": "0d8e2a10-0000-4000-8000-0000000000f9",
                   "anchor": "0d8e2a10-0000-4000-8000-0000000000fa",
                   "file": "cellar.slothmap", "label": "Cellar door" },
            "bidirectional": true, "trigger": "enter", "elevationChange": 0, "state": "dormant"
        }),
    ] {
        doc.portals.push(serde_json::from_value(p).unwrap());
    }
    write_map_file(&path, &doc).unwrap();
    let repo = FileSceneRepository;
    let scene = repo.load(&path).unwrap();
    assert_eq!(scene.portals[0].label, "Stairs down");
    assert_eq!(scene.portals[0].anchor.rect.max, Point::new(11.0, 6.0));
    assert!(
        matches!(scene.portals[1].target, Target::Elsewhere { ref label, .. } if label == "Cellar door")
    );
    repo.save(&scene, &path).unwrap();
    let saved = file_json(&path);
    assert_eq!(
        saved["portals"][0]["transmits"]["tokens"], true,
        "unknown fields kept"
    );
    assert_eq!(
        saved["portals"][1]["a"]["glow"], true,
        "unknown fields of an end kept"
    );
    assert_eq!(saved["portals"][1]["b"]["file"], "cellar.slothmap");
    assert_eq!(repo.load(&path).unwrap(), scene);
}

#[test]
fn levels_round_trip_with_their_art_and_level_sets() {
    use mapsloth_application::{
        levels, portals,
        ports::SequentialIdGenerator,
        walls::{self, WallSnap},
    };

    let dir = tempfile::tempdir().unwrap();
    let repo = FileSceneRepository;
    let path = dir.path().join("tower.slothmap");
    let scene = repo.load(&fixture_file(dir.path())).unwrap();
    let mut editor = SceneEditor::new(scene);
    let mut ids = SequentialIdGenerator::default();
    let upper = levels::add_level(&mut editor, &mut ids, "Upper floor").unwrap();
    let points = [(1.0, 1.0), (4.0, 1.0)].map(|(x, y)| WallSnap::Grid(Point::new(x, y)));
    walls::add_wall(&mut editor, &mut ids, &points, Blocking::WALL).unwrap();
    // Stairs from the ground floor up here.
    let area = Rect::spanning(Point::new(2.0, 2.0), Point::new(3.0, 3.0));
    let ground = editor.scene().levels()[0].id;
    portals::add_portal(&mut editor, &mut ids, area, ground, Some(area)).unwrap();
    let scene = editor.scene().clone();
    repo.save(&scene, &path).unwrap();

    let saved = file_json(&path);
    assert!(
        saved["portals"][0]["b"]["level"].is_string(),
        "the target's level"
    );
    assert_eq!(saved["levels"].as_array().unwrap().len(), 2);
    assert_eq!(saved["levels"][1]["name"], "Upper floor");
    assert!(
        saved["objects"].as_array().unwrap().is_empty(),
        "art lives in the levels"
    );
    assert_eq!(saved["walls"][1]["levels"].as_array().unwrap().len(), 1);

    let loaded = repo.load(&path).unwrap();
    assert_eq!(loaded.levels().len(), 2);
    assert_eq!(
        loaded.level.name, "Upper floor",
        "it opens on the level it was saved on"
    );
    let mut editor = SceneEditor::new(loaded);
    levels::switch_level(&mut editor, upper).unwrap();
    assert_eq!(editor.scene().level_walls().count(), 1);
    assert_eq!(editor.scene().portals[0].target_level(), Some(upper));
    assert_eq!(editor.scene(), &scene, "nothing lost");
    // Saving again gives the same file.
    let back = repo.load(&path).unwrap();
    repo.save(&back, &path).unwrap();
    assert_eq!(repo.load(&path).unwrap(), back);
}

#[test]
fn a_map_opens_on_the_level_it_was_saved_on_else_on_the_ground() {
    use mapsloth_application::{levels, ports::SequentialIdGenerator};

    let dir = tempfile::tempdir().unwrap();
    let repo = FileSceneRepository;
    let path = dir.path().join("inn.slothmap");
    let scene = repo.load(&fixture_file(dir.path())).unwrap();
    let mut editor = SceneEditor::new(scene);
    let mut ids = SequentialIdGenerator::default();
    let ground = editor.scene().level.id;
    let cellar = levels::add_level_below(&mut editor, &mut ids, "Cellar").unwrap();
    levels::switch_level(&mut editor, ground).unwrap();
    let attic = levels::add_level(&mut editor, &mut ids, "Attic").unwrap();
    let opens_on = |editor: &SceneEditor, level| {
        let mut editor = SceneEditor::new(editor.scene().clone());
        levels::switch_level(&mut editor, level).unwrap();
        repo.save(editor.scene(), &path).unwrap();
        let loaded = repo.load(&path).unwrap();
        assert_eq!(loaded.levels().len(), 3);
        assert_eq!(
            loaded.levels().iter().map(|l| l.id).collect::<Vec<_>>(),
            editor
                .scene()
                .levels()
                .iter()
                .map(|l| l.id)
                .collect::<Vec<_>>(),
            "the levels keep their order"
        );
        assert_eq!(&loaded, editor.scene(), "nothing lost");
        loaded.level.id
    };
    for level in [cellar, ground, attic] {
        assert_eq!(opens_on(&editor, level), level);
    }

    // Files without it (older ones, other tools), or naming a level that
    // isn't there, open on the ground.
    let mut doc = read_map_file(&path).unwrap();
    assert!(doc.current_level.is_some());
    for missing in [
        None,
        Some("6f1c9a52-0000-4000-8000-000000000000".to_string()),
    ] {
        doc.current_level = missing.clone();
        write_map_file(&path, &doc).unwrap();
        assert_eq!(repo.load(&path).unwrap().level.id, ground, "{missing:?}");
    }
}

// The contracts of the storage ports, shared with the in-memory fakes
// (docs/testing-strategy.md, "Adapter contracts").

#[test]
fn the_file_scene_repository_keeps_the_contract() {
    let dir = tempfile::tempdir().unwrap();
    testing::scene_repository_contract(&FileSceneRepository, dir.path());
}

#[test]
fn the_file_recovery_store_keeps_the_contract() {
    let dir = tempfile::tempdir().unwrap();
    let store = mapsloth_adapter_file::FileRecoveryStore::new(dir.path().join("recovery"));
    testing::recovery_store_contract(&store);
}

#[test]
fn the_file_prefab_store_keeps_the_contract() {
    let dir = tempfile::tempdir().unwrap();
    let store = mapsloth_adapter_file::FilePrefabStore::new(dir.path().join("prefabs"));
    testing::prefab_store_contract(&store);
}

#[test]
fn saving_settings_leaves_no_temporary_file_behind() {
    use mapsloth_adapter_file::FileSettingsStore;
    use mapsloth_application::settings::{Settings, SettingsStore};

    let dir = tempfile::tempdir().unwrap();
    let store = FileSettingsStore::new(dir.path().join("settings.json"));
    let settings = Settings {
        autosave_seconds: 45,
        ..Settings::default()
    };
    store.save(&settings).unwrap();
    store.save(&settings).unwrap();
    assert_eq!(store.load().unwrap().autosave_seconds, 45);
    let files: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(files, ["settings.json"]);
}

#[test]
fn a_map_that_would_not_open_again_is_not_saved() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("map.slothmap");
    let repo = FileSceneRepository;
    let mut scene = Scene::new(
        SceneId(1),
        "t",
        Grid::default(),
        Point::new(5.0, 5.0),
        vec![],
    );
    repo.save(&scene, &path).unwrap();
    for bad in [f64::INFINITY, f64::NAN] {
        scene.level.elevation = bad;
        let e = repo.save(&scene, &path).unwrap_err();
        assert!(
            matches!(&e, RepositoryError::Io(m) if m.contains("can't be saved")),
            "{e}"
        );
        // The file saved before is kept as it was.
        assert_eq!(repo.load(&path).unwrap().level.elevation, 0.0);
    }
}

#[test]
fn tile_layers_are_written_only_where_they_differ_from_the_default() {
    let dir = tempfile::tempdir().unwrap();
    let path = fixture_file(dir.path());
    let repo = FileSceneRepository;
    let mut scene = repo.load(&path).unwrap();
    let gm = Layer::new(LayerId(77), "Secrets", LayerKind::Gm);
    assert!(gm.tiles, "GM layers send tiles by default");
    scene.layers.push(gm);
    scene.layers[1].tiles = true;
    repo.save(&scene, &path).unwrap();
    let saved = file_json(&path);
    let layers = saved["layers"].as_array().unwrap();
    assert!(
        layers[0].get("tiles").is_none(),
        "the default isn't written"
    );
    assert_eq!(layers[1]["tiles"], true);
    assert!(layers[3].get("tiles").is_none(), "nor the GM layer's");
    assert_eq!(repo.load(&path).unwrap(), scene);
    let mut scene = repo.load(&path).unwrap();
    scene.layers[3].tiles = false;
    repo.save(&scene, &path).unwrap();
    assert_eq!(file_json(&path)["layers"][3]["tiles"], false);
    assert!(!repo.load(&path).unwrap().layers[3].tiles);
}

#[test]
fn a_layer_s_lock_is_saved_and_written_only_when_on() {
    let dir = tempfile::tempdir().unwrap();
    let path = fixture_file(dir.path());
    let repo = FileSceneRepository;
    let mut scene = repo.load(&path).unwrap();
    scene.layers[1].locked = true;
    repo.save(&scene, &path).unwrap();
    let saved = file_json(&path);
    assert!(saved["layers"][0].get("locked").is_none());
    assert_eq!(saved["layers"][1]["locked"], true);
    assert_eq!(repo.load(&path).unwrap(), scene);
}

#[test]
fn a_folder_lists_its_map_files_only() {
    let dir = tempfile::tempdir().unwrap();
    let temple = fixture_file(dir.path());
    std::fs::write(dir.path().join("notes.txt"), b"x").unwrap();
    std::fs::create_dir(dir.path().join("packs.slothmap")).unwrap();
    let maps = FileSceneRepository.list(dir.path()).unwrap();
    assert_eq!(maps.len(), 1);
    assert_eq!(maps[0].path, temple);
    assert!(maps[0].modified > 1_700_000_000, "{}", maps[0].modified);
    let missing = FileSceneRepository.list(&dir.path().join("nowhere"));
    assert_eq!(missing.unwrap(), vec![]);
}
