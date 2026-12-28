use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::Mutex,
    thread,
};

use mapsloth_application::bake::Baked;
use mapsloth_domain::{
    geometry::Point,
    id::{SceneId, WallId},
    opaque::Opaque,
    scene::Grid,
    wall::{Blocking, Wall},
};

use super::{documents::*, relay::*, *};

#[test]
fn nested_scene_folders_are_read_from_the_structure() {
    // As the relay (3.4.1) answers.
    let folders = json!({
        "Campaign": {
            "id": "a", "uuid": "Folder.a", "type": "Scene",
            "Act 1": { "id": "b", "uuid": "Folder.b", "type": "Scene",
                "Town": { "id": "c", "uuid": "Folder.c", "type": "Scene" } }
        },
        "Heroes": { "id": "d", "uuid": "Folder.d", "type": "Actor" }
    });
    let mut out = Vec::new();
    scene_folders(&folders, &[], &mut out);
    out.sort();
    let labels: Vec<(String, &str)> = out.iter().map(|f| (f.label(), f.id.as_str())).collect();
    assert_eq!(
        labels,
        [
            ("Campaign".to_string(), "a"),
            ("Campaign / Act 1".to_string(), "b"),
            ("Campaign / Act 1 / Town".to_string(), "c"),
        ]
    );
}

#[test]
fn every_door_sound_has_its_foundry_files() {
    let mut seen = HashSet::new();
    for sound in DoorSound::ALL {
        let (open, close) = door_sound_files(sound);
        assert_ne!(open, close, "{sound:?}");
        assert!(seen.insert(open), "{sound:?} opens like another");
    }
    assert_eq!(
        door_sound_files(DoorSound::WoodBasic),
        ("wood/open", "wood/close")
    );
}

/// Fetches a door sound through the relay: set `MAPSLOTH_RELAY_URL`,
/// `MAPSLOTH_RELAY_KEY_FILE`, `MAPSLOTH_RELAY_CLIENT` (an open world)
/// and run with `--ignored`.
#[test]
#[ignore = "needs a relay and an open world"]
fn a_door_sound_comes_through_the_relay() {
    let env = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} is not set"));
    let connection = Connection {
        url: env("MAPSLOTH_RELAY_URL"),
        key: std::fs::read_to_string(env("MAPSLOTH_RELAY_KEY_FILE"))
            .unwrap()
            .trim()
            .to_string(),
    };
    let files = FoundryVttLink::default()
        .door_sound(
            &connection,
            &env("MAPSLOTH_RELAY_CLIENT"),
            DoorSound::WoodCreaky,
        )
        .unwrap();
    assert_eq!(&files.open[..4], b"OggS");
    assert_eq!(&files.close[..4], b"OggS");
}

#[test]
fn only_foundry_14_and_later_is_sent_to() {
    assert!(supported("14.367"));
    assert!(supported("15"));
    assert!(!supported("13.351"));
    assert!(!supported(""));
}

#[test]
fn folders_are_safe_names() {
    assert_eq!(folder_name("Old Mill (v2)"), "Old-Mill--v2");
    assert_eq!(folder_name("../.."), "map");
    assert_eq!(folder_name("tower_1"), "tower_1");
    assert_eq!(folder_name("Mühle und Furt"), "Muehle-und-Furt");
    assert_eq!(folder_name("Große Öde"), "Grosse-Oede");
}

fn scene(walls: Value, lights: Value, levels: Value) -> Value {
    json!({ "_id": "scene", "walls": walls, "lights": lights, "levels": levels, "regions": [] })
}

#[test]
fn documents_are_marked_and_unchanged_ones_keep_their_ids() {
    let wall = json!({ "c": [0, 0, 100, 0] });
    let a = marked(scene(
        json!([wall, wall, { "c": [0, 0, 0, 100] }]),
        json!([{ "x": 5 }]),
        json!([{ "_id": "level1", "name": "Ground" }]),
    ));
    let ids: Vec<&str> = a["walls"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["_id"].as_str().unwrap())
        .collect();
    // Doubled walls still get distinct ids, all 16 hex digits.
    assert_eq!(ids.iter().collect::<HashSet<_>>().len(), 3);
    assert!(ids.iter().all(|i| i.len() == 16));
    assert_eq!(a["levels"][0]["_id"], "level1");
    assert!(a["levels"][0]["flags"][SCOPE]["hash"].is_string());
    assert_eq!(a["flags"][SCOPE]["export"], 1);
    // The same data marks the same way.
    let b = marked(scene(
        json!([wall, wall, { "c": [0, 0, 0, 100] }]),
        json!([{ "x": 5 }]),
        json!([{ "_id": "level1", "name": "Ground" }]),
    ));
    assert_eq!(a, b);
}

#[test]
fn stale_documents_are_ours_that_are_gone_or_changed() {
    let old = marked(scene(
        json!([{ "c": [0, 0, 100, 0] }, { "c": [0, 0, 0, 100] }]),
        json!([{ "x": 5 }]),
        json!([{ "_id": "level1", "name": "Ground" }, { "_id": "level2", "name": "Roof" }]),
    ));
    // Someone drew a wall in Foundry: not ours, never removed.
    let mut old = old;
    old["walls"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "_id": "drawnInFoundry01", "c": [1, 1, 2, 2] }));
    let new = marked(scene(
        json!([{ "c": [0, 0, 100, 0] }]),
        json!([{ "x": 6 }]),
        json!([{ "_id": "level1", "name": "Ground floor" }]),
    ));
    let (before, after) = stale(&old, &new, false);
    let gone_wall = format!("Wall.{}", old["walls"][1]["_id"].as_str().unwrap());
    let changed_light = format!("AmbientLight.{}", old["lights"][0]["_id"].as_str().unwrap());
    assert_eq!(before, vec![gone_wall, changed_light]);
    // The renamed level is updated in place; the gone one goes last.
    assert_eq!(after, vec!["Level.level2".to_string()]);
}

#[test]
fn tiles_the_gm_changed_stay_until_their_object_changes() {
    let tile = |x: i64| json!({ "x": x, "y": 0, "width": 100, "height": 100, "hidden": true });
    let mut old = marked(json!({ "tiles": [tile(0), tile(100)] }));
    // Revealed in play: Foundry's copy differs, its mark stays.
    old["tiles"][0]["hidden"] = json!(false);
    // Drawn in Foundry: no mark.
    old["tiles"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "_id": "theirTile0000001", "x": 5 }));
    // Sent again: the first unchanged, the second moved in MapSloth.
    let new = marked(json!({ "tiles": [tile(0), tile(300)] }));
    for adopt in [false, true] {
        let (before, _) = stale(&old, &new, adopt);
        let moved = format!("Tile.{}", old["tiles"][1]["_id"].as_str().unwrap());
        assert_eq!(before, vec![moved], "neither the unchanged one nor theirs");
    }
    let posted = without_unchanged_tiles(&old, new.clone());
    let ids: Vec<&str> = posted["tiles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["_id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        [new["tiles"][1]["_id"].as_str().unwrap()],
        "the unchanged tile isn't sent over the revealed one"
    );
}

#[test]
fn a_scene_mapsloth_did_not_send_has_all_its_documents_replaced() {
    // Imported by hand: nothing marked.
    let old = scene(
        json!([{ "_id": "handWall00000001", "c": [1, 1, 2, 2] }]),
        json!([{ "_id": "handLight0000001", "x": 5 }]),
        json!([{ "_id": "theirLevel000001", "name": "Ground" }]),
    );
    assert!(!sent_by_mapsloth(&old));
    let new = marked(scene(
        json!([{ "c": [0, 0, 100, 0] }]),
        json!([]),
        json!([{ "_id": "level1", "name": "Ground" }]),
    ));
    assert!(sent_by_mapsloth(&new));
    let (before, after) = stale(&old, &new, true);
    assert_eq!(
        before,
        ["Wall.handWall00000001", "AmbientLight.handLight0000001"]
    );
    assert_eq!(after, ["Level.theirLevel000001"]);
    assert_eq!(stale(&old, &new, false), (vec![], vec![]), "else kept");
}

#[test]
fn an_update_keeps_the_scenes_own_settings_and_other_flags() {
    let old = json!({
        "_id": "s", "name": "Old name", "navigation": false,
        "ownership": { "default": 2 }, "folder": "f1",
        "tokens": [{ "_id": "t" }],
        "flags": { "other-module": { "x": 1 }, "mapsloth": { "export": 1 } },
    });
    let new = json!({ "_id": "s", "name": "New name", "flags": { "mapsloth": { "export": 1 } } });
    let kept = keep_theirs(&old, new);
    assert_eq!(kept["name"], "New name", "ours win");
    assert_eq!(kept["navigation"], false);
    assert_eq!(kept["ownership"]["default"], 2);
    assert!(kept.get("tokens").is_none(), "merged by the relay");
    assert!(kept.get("folder").is_none(), "set apart");
    assert_eq!(kept["flags"]["other-module"]["x"], 1);
    assert_eq!(kept["flags"]["mapsloth"]["export"], 1);
}

#[test]
fn images_go_as_lossless_webp_and_opaque_ones_smaller_as_jpeg() {
    let image = |alpha| DecodedImage {
        width: 4,
        height: 4,
        rgba: [90, 120, 60, alpha].repeat(16),
    };
    let webp = encode(&image(255), false).unwrap();
    assert_eq!((webp.extension, webp.mime), ("webp", "image/webp"));
    assert_eq!(&webp.bytes[8..12], b"WEBP");
    let jpeg = encode(&image(255), true).unwrap();
    assert_eq!(
        (jpeg.extension, &jpeg.bytes[..2]),
        ("jpg", &[0xff, 0xd8][..])
    );
    // Transparent: keeps its alpha.
    assert_eq!(encode(&image(128), true).unwrap().extension, "webp");
    // The same pixels, the same bytes: the hash names an image.
    assert_eq!(encode(&image(255), false).unwrap().bytes, webp.bytes);
}

#[test]
fn thumbnails_are_400_pixels_wide_at_most_and_keep_their_shape() {
    let image = |width, height| DecodedImage {
        width,
        height,
        rgba: [90, 120, 60, 255].repeat((width * height) as usize),
    };
    let small = thumbnail(&image(1000, 750));
    assert_eq!((small.width, small.height), (400, 300));
    assert_eq!(small.rgba.len(), 400 * 300 * 4);
    assert_eq!(&small.rgba[..4], &[90, 120, 60, 255], "the same colour");
    let narrow = thumbnail(&image(300, 900));
    assert_eq!((narrow.width, narrow.height), (300, 900), "not enlarged");
    let strip = thumbnail(&image(4000, 5));
    assert_eq!((strip.width, strip.height), (400, 1), "never 0 high");
}

#[test]
fn image_sources_are_renamed_wherever_the_scene_names_them() {
    let mut doc = json!({ "levels": [{ "background": { "src": "mapsloth/m/m.png" } }],
        "walls": [{ "animation": { "texture": "mapsloth/m/m.png" } }], "name": "mapsloth/m/m.png x" });
    rename_source(&mut doc, "mapsloth/m/m.png", "mapsloth/m/m.webp?v=1");
    assert_eq!(
        doc["levels"][0]["background"]["src"],
        "mapsloth/m/m.webp?v=1"
    );
    assert_eq!(
        doc["walls"][0]["animation"]["texture"],
        "mapsloth/m/m.webp?v=1"
    );
    assert_eq!(doc["name"], "mapsloth/m/m.png x", "only whole sources");
    assert!(sources(&doc).contains("mapsloth/m/m.webp?v=1"));
}

#[test]
fn another_scene_is_updated_under_its_own_id() {
    let doc = json!({
        "_id": "aaaa000000000001",
        "regions": [{ "behaviors": [{ "system": {
            "destinations": ["Scene.aaaa000000000001.Region.r2"] } }] }],
    });
    let moved = retarget(doc, "aaaa000000000001", "TheirSceneId0001");
    assert_eq!(moved["_id"], "TheirSceneId0001");
    assert_eq!(
        moved["regions"][0]["behaviors"][0]["system"]["destinations"][0],
        "Scene.TheirSceneId0001.Region.r2"
    );
}

#[test]
fn the_structure_lists_scenes_at_the_top_and_in_folders() {
    // As the relay (3.4.1) answers.
    let data = json!({
        "folders": { "Probe": { "id": "f1", "uuid": "Folder.f1", "type": "Scene",
            "Inner": { "id": "f2", "uuid": "Folder.f2", "type": "Scene",
                "entities": [{ "uuid": "Scene.s1", "name": "Crypt", "id": "s1", "type": "Scene" }] } } },
        "entities": { "scenes": [{ "uuid": "Scene.s2", "name": "Alley", "id": "s2", "type": "Scene" }] }
    });
    let s = structure(&data);
    let folders: Vec<String> = s.folders.iter().map(VttFolder::label).collect();
    assert_eq!(folders, ["Probe", "Probe / Inner"]);
    let scenes: Vec<(&str, Option<&str>)> = s
        .scenes
        .iter()
        .map(|s| (s.name.as_str(), s.folder.as_deref()))
        .collect();
    assert_eq!(scenes, [("Alley", None), ("Crypt", Some("f2"))]);
}

#[test]
fn clients_become_worlds() {
    let w = world(&json!({
        "clientId": "fvtt_1", "worldId": "dev", "worldTitle": "Dev",
        "foundryVersion": "14.367", "systemTitle": "D&D", "isOnline": true
    }))
    .unwrap();
    assert_eq!(
        (w.id.as_str(), w.title.as_str(), w.online),
        ("fvtt_1", "Dev", true)
    );
    assert!(world(&json!({ "worldId": "x" })).is_none());
}

/// Sends a scene to a real relay, changes it, sends it again, and
/// removes it. Runs only when asked (`cargo test -- --ignored`) with
/// `MAPSLOTH_RELAY_URL`, `MAPSLOTH_RELAY_KEY_FILE` and
/// `MAPSLOTH_RELAY_CLIENT` (a test world's client id) set.
/// Tiles against a real world (ADR-0084): a revealed tile stays revealed
/// on a re-send until its object changes; a tile drawn in Foundry stays.
/// Needs the variables of
/// [`a_scene_is_sent_updated_and_keeps_what_was_added_in_foundry`].
#[test]
#[ignore = "needs a Foundry world behind a REST API relay"]
fn tiles_keep_what_the_gm_did_in_a_real_world() {
    use mapsloth_application::{
        bake::Baked,
        tiles::{Tile, TileImage},
    };
    use mapsloth_domain::{
        geometry::Point,
        id::{ObjectId, SceneId},
        level::LevelInfo,
        scene::Grid,
    };
    use mapsloth_plugin_api::SceneOptions;
    let env = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} is not set"));
    let connection = Connection {
        url: env("MAPSLOTH_RELAY_URL"),
        key: std::fs::read_to_string(env("MAPSLOTH_RELAY_KEY_FILE"))
            .unwrap()
            .trim()
            .to_string(),
    };
    let link = FoundryVttLink::default();
    let world = link
        .worlds(&connection)
        .unwrap()
        .into_iter()
        .find(|w| w.id == env("MAPSLOTH_RELAY_CLIENT"))
        .expect("the test world is connected");
    assert!(world.online, "open the test world as GM");
    let scene = Scene::new(
        SceneId(0x5eed_0000_7e57_0002),
        "MapSloth tile test",
        Grid::default(),
        Point::new(6.0, 4.0),
        vec![],
    );
    let levels = vec![LevelBake {
        info: LevelInfo::ground(),
        baked: Baked {
            image: DecodedImage {
                width: 600,
                height: 400,
                rgba: [60, 70, 60, 255].repeat(600 * 400),
            },
            pixels_per_cell: 100,
            missing: Vec::new(),
        },
        foreground: None,
    }];
    let art = |x: f64| SeparateArt {
        tiles: vec![Tile {
            object: ObjectId(1),
            level: LevelInfo::ground().id,
            key: "chest".into(),
            center: Point::new(x, 2.0),
            size: Point::new(1.0, 1.0),
            rotation: 0.0,
            mirror: false,
            alpha: 1.0,
            hidden: true,
            sort: 0,
        }],
        tile_images: vec![TileImage {
            key: "chest".into(),
            image: DecodedImage {
                width: 4,
                height: 4,
                rgba: [200, 150, 50, 255].repeat(16),
            },
        }],
        ..SeparateArt::default()
    };
    let id = doc_id(scene.id.0);
    let to = Destination {
        world: &world,
        scene: &id,
        folder: None,
        files: "tile-test",
        smaller_images: false,
        options: SceneOptions::default(),
    };
    let relay = Relay::new(&connection, None);
    let tiles = || relay.scene(&world, &id).unwrap().unwrap()["tiles"].clone();
    let send = |art: &SeparateArt| {
        link.send(&connection, &to, &scene, &levels, art, &mut |_, _| Ok(()))
            .unwrap()
    };
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        send(&art(2.0));
        let sent = tiles();
        assert_eq!(sent.as_array().unwrap().len(), 1);
        assert_eq!(sent[0]["hidden"], true);
        assert_eq!(
            (sent[0]["x"].as_f64(), sent[0]["width"].as_f64()),
            (Some(150.0), Some(100.0))
        );
        assert!(
            sent[0]["texture"]["src"]
                .as_str()
                .unwrap()
                .contains("-tile-chest.webp?v=")
        );
        let ours = sent[0]["_id"].as_str().unwrap().to_string();
        // The GM reveals it and draws a tile of their own.
        relay
            .update(
                &world,
                &format!("Scene.{id}.Tile.{ours}"),
                &json!({ "hidden": false }),
            )
            .unwrap();
        relay
            .post(
                "/canvas/tiles",
                &world,
                &json!({ "sceneId": id, "data": {
                    "texture": { "src": "icons/svg/chest.svg" },
                    "x": 400, "y": 100, "width": 100, "height": 100 } }),
            )
            .unwrap();
        // Sent again, unchanged: still revealed, theirs still there.
        send(&art(2.0));
        let again = tiles();
        assert_eq!(again.as_array().unwrap().len(), 2, "{again}");
        let mine = again
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["_id"] == ours.as_str())
            .unwrap();
        assert_eq!(mine["hidden"], false, "the reveal stays");
        // Moved in MapSloth: replaced, hidden again; theirs stays.
        send(&art(3.0));
        let moved = tiles();
        let moved = moved.as_array().unwrap();
        assert_eq!(moved.len(), 2, "{moved:?}");
        let new = moved.iter().find(|t| !t["flags"][SCOPE].is_null()).unwrap();
        assert_ne!(new["_id"], ours.as_str());
        assert_eq!(
            (new["hidden"].clone(), new["x"].as_f64()),
            (json!(true), Some(250.0))
        );
        assert!(
            moved
                .iter()
                .any(|t| t["texture"]["src"] == "icons/svg/chest.svg")
        );
    }));
    let cleanup = relay.delete_from("/scene", &world, ("sceneId", &id));
    if let Err(panic) = result {
        std::panic::resume_unwind(panic);
    }
    cleanup.unwrap();
}

#[test]
#[ignore = "needs a Foundry world behind a REST API relay"]
fn a_scene_is_sent_updated_and_keeps_what_was_added_in_foundry() {
    use mapsloth_application::bake::Baked;
    use mapsloth_domain::{
        light::{LightAnimation, LightAnimationKind},
        wall::{OneWay, Proximity, ProximityMode},
    };
    use mapsloth_plugin_api::SceneOptions;

    use mapsloth_domain::{
        color::Color,
        door::{Door, DoorAnimation, DoorKind, DoorState},
        geometry::Point,
        id::{DoorId, LightId, SceneId, WallId},
        level::LevelInfo,
        light::Light,
        opaque::Opaque,
        scene::Grid,
        wall::{Blocking, Wall},
    };

    let env = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} is not set"));
    let connection = Connection {
        url: env("MAPSLOTH_RELAY_URL"),
        key: std::fs::read_to_string(env("MAPSLOTH_RELAY_KEY_FILE"))
            .unwrap()
            .trim()
            .to_string(),
    };
    let link = FoundryVttLink::default();
    let world = link
        .worlds(&connection)
        .unwrap()
        .into_iter()
        .find(|w| w.id == env("MAPSLOTH_RELAY_CLIENT"))
        .expect("the test world is connected");
    assert!(world.online, "open the test world as GM");

    let wall = |id: u128, a: (f64, f64), b: (f64, f64)| Wall {
        id: WallId(id),
        points: vec![Point::new(a.0, a.1), Point::new(b.0, b.1)],
        blocks: Blocking::WALL,
        levels: Vec::new(),
        style: None,
        thickness: None,
        shadow: false,
        one_way: None,
        proximity: None,
        opaque: Opaque::default(),
    };
    let mut scene = Scene::new(
        SceneId(0x5eed_0000_7e57_0001),
        "MapSloth link test",
        Grid::default(),
        Point::new(8.0, 6.0),
        vec![],
    );
    scene.walls = vec![
        wall(1, (1.0, 1.0), (7.0, 1.0)),
        wall(2, (7.0, 1.0), (7.0, 5.0)),
    ];
    scene.lights.push(Light {
        id: LightId(1),
        position: Point::new(4.0, 3.0),
        bright: 2.0,
        dim: 4.0,
        color: Color::rgb(255, 200, 140),
        intensity: 0.5,
        on: true,
        angle: 360.0,
        rotation: 0.0,
        levels: Vec::new(),
        // Foundry has to accept what MapSloth adds (ADR-0082, ADR-0083).
        animation: Some(LightAnimation::new(LightAnimationKind::Flame)),
        opaque: Opaque::default(),
    });
    // Runs east: blocks from the north.
    scene.walls[0].one_way = Some(OneWay::Left);
    scene.walls[1].proximity = Some(Proximity {
        mode: ProximityMode::Far,
        distance: 1.0,
    });
    scene.doors.push(Door {
        id: DoorId(1),
        wall: WallId(2),
        segment: 0,
        span: (0.25, 0.5),
        kind: DoorKind::Door,
        state: DoorState::Closed,
        art: None,
        animation: DoorAnimation::default(),
        sound: Some(DoorSound::WoodBasic),
        opaque: Opaque::default(),
    });
    scene.walls[0].proximity = Some(Proximity {
        mode: ProximityMode::Near,
        distance: 1.5,
    });
    let (w, h) = (800u32, 600u32);
    let levels = vec![LevelBake {
        info: LevelInfo::ground(),
        baked: Baked {
            image: DecodedImage {
                width: w,
                height: h,
                rgba: [70, 90, 60, 255].repeat((w * h) as usize),
            },
            pixels_per_cell: 100,
            missing: Vec::new(),
        },
        foreground: None,
    }];
    let id = doc_id(scene.id.0);
    let relay = Relay::new(&connection, None);
    let ids = |s: &Value, c: &str| -> Vec<String> {
        s[c].as_array()
            .unwrap()
            .iter()
            .map(|d| d["_id"].as_str().unwrap().to_string())
            .collect()
    };

    let to = Destination {
        world: &world,
        scene: &id,
        folder: None,
        files: "link-test",
        smaller_images: false,
        options: SceneOptions::default(),
    };
    assert_eq!(
        link.scene_state(&connection, &world, &id).unwrap(),
        SceneState::Missing
    );
    let first = link
        .send(
            &connection,
            &to,
            &scene,
            &levels,
            &SeparateArt::default(),
            &mut |_, _| Ok(()),
        )
        .unwrap();
    assert!(first.created);
    assert_eq!(
        link.scene_state(&connection, &world, &id).unwrap(),
        SceneState::Sent
    );
    let sent = relay.scene(&world, &id).unwrap().unwrap();
    assert_eq!(
        ids(&sent, "walls").len(),
        4,
        "one, and three around the door"
    );
    let light = &sent["lights"][0]["config"]["animation"];
    assert_eq!(
        (light["type"].as_str(), light["speed"].as_f64()),
        (Some("flame"), Some(5.0)),
        "Foundry kept the animation"
    );
    let one_way = sent["walls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["dir"] != 0)
        .expect("Foundry kept the one-way wall");
    assert_eq!(
        (
            one_way["sight"].as_f64(),
            one_way["threshold"]["sight"].as_f64()
        ),
        (Some(30.0), Some(7.5)),
        "1.5 cells of 5 ft"
    );
    assert_eq!(one_way["dir"], 1, "kept: blocks from the north");
    let walls = sent["walls"].as_array().unwrap();
    assert!(
        walls
            .iter()
            .any(|w| w["door"] == 1 && w["doorSound"] == "woodBasic"),
        "Foundry kept the door's sound: {walls:?}"
    );
    assert!(
        walls
            .iter()
            .any(|w| w["sight"] == 40 && w["threshold"]["sight"] == 5.0),
        "Foundry kept the far wall"
    );
    let kept_wall = ids(&sent, "walls")[0].clone();
    // A wall drawn in Foundry, not by MapSloth.
    relay
        .post(
            "/canvas/walls",
            &world,
            &json!({ "sceneId": id, "data": { "c": [100, 500, 700, 500] } }),
        )
        .unwrap();

    // Into a nested folder made for it.
    let parent = link
        .create_folder(&connection, &world, "MapSloth link test", None)
        .unwrap();
    let child = link
        .create_folder(&connection, &world, "Nested", Some(&parent))
        .unwrap();
    let folders = link.structure(&connection, &world).unwrap().folders;

    // One wall gone, the light moved.
    scene.walls.truncate(1);
    scene.doors.clear();
    scene.lights[0].position = Point::new(2.0, 2.0);
    let second = link
        .send(
            &connection,
            &Destination {
                folder: Some(&child.id),
                ..to
            },
            &scene,
            &levels,
            &SeparateArt::default(),
            &mut |_, _| Ok(()),
        )
        .unwrap();
    let updated = relay.scene(&world, &id).unwrap().unwrap();
    let listed = link.structure(&connection, &world).unwrap().scenes;
    // Changed in Foundry, then sent again without a folder: both stay;
    // the send's own options (navigation, start view) are written.
    relay
        .update(
            &world,
            &format!("Scene.{id}"),
            &json!({ "navName": "Named in Foundry" }),
        )
        .unwrap();
    let options = SceneOptions {
        navigation: false,
        activate: false,
        start_view: Some((Point::new(2.0, 3.0), 50.0)),
    };
    link.send(
        &connection,
        &Destination { options, ..to },
        &scene,
        &levels,
        &SeparateArt::default(),
        &mut |_, _| Ok(()),
    )
    .unwrap();
    let third = relay.scene(&world, &id).unwrap().unwrap();

    // A scene made by hand in Foundry, then updated with the map.
    let theirs = "MapSlothHand0001";
    relay
        .post(
            "/create",
            &world,
            &json!({ "entityType": "Scene", "keepId": true, "data": {
                "_id": theirs, "name": "Made by hand",
                "walls": [{ "_id": "handWall00000001", "c": [0, 0, 50, 50] }] } }),
        )
        .unwrap();
    let state = link.scene_state(&connection, &world, theirs).unwrap();
    let adopted = link
        .send(
            &connection,
            &Destination {
                scene: theirs,
                smaller_images: true,
                ..to
            },
            &scene,
            &levels,
            &SeparateArt::default(),
            &mut |_, _| Ok(()),
        )
        .unwrap();
    let replaced = relay.scene(&world, theirs).unwrap().unwrap();
    let cleanup_theirs = relay.delete_from("/scene", &world, ("sceneId", theirs));
    let cleanup = relay.delete_from("/scene", &world, ("sceneId", &id));
    for folder in [&child, &parent] {
        relay
            .delete_from("/delete-folder", &world, ("folderId", &folder.id))
            .unwrap();
    }
    assert!(folders.contains(&child), "{folders:?}");
    assert_eq!(child.label(), "MapSloth link test / Nested");
    assert_eq!(updated["folder"], child.id.as_str(), "moved into it");
    assert_eq!(third["folder"], child.id.as_str(), "stays in it");
    assert_eq!(third["navName"], "Named in Foundry", "kept");
    assert_eq!(third["navigation"], false, "the send's option");
    assert_eq!(
        (
            third["initial"]["x"].as_f64(),
            third["initial"]["y"].as_f64(),
            third["initial"]["scale"].as_f64()
        ),
        (Some(200.0), Some(300.0), Some(0.5)),
        "start view: cells × 100 px, 50 px per cell on screen = 0.5"
    );
    let thumb = third["thumb"].as_str().unwrap();
    assert!(
        thumb.contains("/MapSloth-link-test-thumb.webp?v="),
        "{thumb}"
    );
    assert!(
        listed
            .iter()
            .any(|s| s.id == id && s.folder.as_deref() == Some(child.id.as_str())),
        "{listed:?}"
    );
    cleanup_theirs.unwrap();
    assert_eq!(state, SceneState::Other);
    assert!(!adopted.created);
    assert_eq!(replaced["_id"], theirs, "kept its id");
    assert_eq!(
        ids(&replaced, "walls"),
        vec![kept_wall.clone()],
        "the hand-made wall replaced by ours"
    );
    assert_eq!(replaced["levels"].as_array().unwrap().len(), 1);
    let src = replaced["levels"][0]["background"]["src"].as_str().unwrap();
    assert!(src.contains(".jpg?v="), "opaque, smaller: JPEG ({src})");
    assert!(!second.created);
    assert_eq!(
        (first.images, second.images, second.unchanged),
        (1, 0, 1),
        "the level image didn't change: not uploaded again"
    );
    let src = updated["levels"][0]["background"]["src"].as_str().unwrap();
    assert!(
        src.starts_with(&format!(
            "worlds/{}/scenes/MapSloth-link-test/MapSloth-link-test.webp?v=",
            world.world
        )),
        "{src}"
    );
    assert_eq!(
        second.removed, 4,
        "the gone wall (three pieces around the door) and the moved light"
    );
    let walls = ids(&updated, "walls");
    assert_eq!(walls.len(), 2, "our wall and the one drawn in Foundry");
    assert!(walls.contains(&kept_wall), "an unchanged wall keeps its id");
    assert_eq!(updated["lights"].as_array().unwrap().len(), 1);
    assert_eq!(updated["lights"][0]["x"], 200.0);
    cleanup.unwrap();
}

/// A relay holding one scene at most, on this computer.
struct FakeRelay {
    url: String,
    /// Each request (`POST /create`) and what it sent.
    requests: Arc<Mutex<Vec<(String, Value)>>>,
}

impl FakeRelay {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&requests);
        thread::spawn(move || {
            let mut scene = Value::Null;
            for stream in listener.incoming() {
                let (request, body) = read_request(stream.as_ref().unwrap());
                let answer = match request.as_str() {
                    "GET /scene" if scene.is_null() => json!({ "error": "Scene not found" }),
                    "GET /scene" => json!({ "data": scene }),
                    _ => json!({ "success": true }),
                };
                if request == "POST /create" {
                    scene = body["data"].clone();
                }
                seen.lock().unwrap().push((request, body));
                let text = answer.to_string();
                write!(
                    stream.unwrap(),
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{text}",
                    text.len()
                )
                .unwrap();
            }
        });
        Self { url, requests }
    }

    /// The requests since the last call, without what they sent.
    fn take(&self) -> Vec<String> {
        let requests = std::mem::take(&mut *self.requests.lock().unwrap());
        requests.into_iter().map(|(request, _)| request).collect()
    }
}

/// `METHOD /path` (without the query) and the JSON sent along.
fn read_request(stream: &TcpStream) -> (String, Value) {
    let mut reader = BufReader::new(stream);
    let mut first = String::new();
    reader.read_line(&mut first).unwrap();
    let mut length = 0;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let line = line.trim().to_lowercase();
        if line.is_empty() {
            break;
        }
        if let Some(n) = line.strip_prefix("content-length:") {
            length = n.trim().parse().unwrap();
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    let request = first
        .split(['?', ' '])
        .take(2)
        .collect::<Vec<_>>()
        .join(" ");
    (
        request,
        serde_json::from_slice(&body).unwrap_or(Value::Null),
    )
}

#[test]
fn a_send_uploads_creates_and_only_updates_what_changed() {
    let relay = FakeRelay::start();
    let connection = Connection {
        url: relay.url.clone(),
        key: "key".into(),
    };
    let world = World {
        id: "client".into(),
        world: "dev".into(),
        title: "Dev".into(),
        version: "14.367".into(),
        system: String::new(),
        online: true,
    };
    let mut scene = Scene::new(
        SceneId(1),
        "Mill",
        Grid::default(),
        Point::new(4.0, 4.0),
        vec![],
    );
    let level = LevelBake {
        info: scene.level.clone(),
        baked: Baked {
            image: DecodedImage {
                width: 1,
                height: 1,
                rgba: vec![9, 9, 9, 255],
            },
            pixels_per_cell: 1,
            missing: Vec::new(),
        },
        foreground: None,
    };
    let send = |scene: &Scene, activate| {
        let to = Destination {
            world: &world,
            scene: "0000000000000001",
            folder: None,
            files: "mill",
            smaller_images: false,
            options: SceneOptions {
                activate,
                ..SceneOptions::default()
            },
        };
        let levels = std::slice::from_ref(&level);
        let art = SeparateArt::default();
        FoundryVttLink::default()
            .send(&connection, &to, scene, levels, &art, &mut |_, _| Ok(()))
            .unwrap()
    };
    scene.walls.push(wall(4.0));
    let sent = send(&scene, true);
    assert!(sent.created);
    assert_eq!((sent.images, sent.unchanged, sent.removed), (1, 0, 0));
    assert_eq!(
        relay.take(),
        [
            "GET /scene",
            "POST /upload",
            "POST /upload",
            "POST /create",
            "PUT /update"
        ],
        "the image, the thumbnail, the scene, then it is activated"
    );
    let sent = send(&scene, false);
    assert!(!sent.created);
    assert_eq!((sent.images, sent.unchanged, sent.removed), (0, 1, 0));
    assert_eq!(relay.take(), ["GET /scene", "POST /create"]);
    scene.walls[0] = wall(2.0);
    assert_eq!(send(&scene, false).removed, 1);
    assert_eq!(
        relay.take(),
        ["GET /scene", "DELETE /delete", "POST /create"],
        "the changed wall goes before the scene is sent"
    );
}

/// A wall from the map's corner to (`x`, 0).
fn wall(x: f64) -> Wall {
    Wall {
        id: WallId(1),
        points: vec![Point::new(0.0, 0.0), Point::new(x, 0.0)],
        blocks: Blocking::WALL,
        levels: Vec::new(),
        style: None,
        thickness: None,
        shadow: false,
        one_way: None,
        proximity: None,
        opaque: Opaque::default(),
    }
}

#[test]
fn a_relay_that_is_not_there_is_told_in_plain_words() {
    // A port nothing listens on: taken, then given back.
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = free.local_addr().unwrap();
    drop(free);
    let error = ureq::get(format!("http://{address}/")).call().unwrap_err();
    let told = unreachable(&error).to_string();
    assert!(told.contains("nothing answers at this address"), "{told}");
    assert!(!told.contains("os error"), "{told}");
    let told = unreachable(&ureq::Error::HostNotFound).to_string();
    assert!(told.contains("no server with this name"), "{told}");
}
