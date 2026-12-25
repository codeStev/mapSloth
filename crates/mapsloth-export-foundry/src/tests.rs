//! Tests of the Foundry scene data.

use mapsloth_application::{
    bake::{Baked, DoorImage, SeparateArt},
    ports::DecodedImage,
    testing::assert_golden,
};
use mapsloth_domain::{
    door::{Door, DoorKind, DoorState},
    fluid::{Fluid, FluidKind},
    geometry::{Point, Rect},
    id::{AnchorId, DoorId, FluidId, LevelId, LightId, PortalId, SceneId, WallId},
    level::{Level, LevelInfo},
    light::Light,
    opaque::Opaque,
    portal::{Anchor, Portal, Target, Trigger},
    scene::Grid,
    wall::{Blocking, Wall},
};
use serde_json::{Value, json};

use super::*;
use crate::scene::level_doc_id;

fn one(baked: Baked) -> Vec<LevelBake> {
    vec![LevelBake {
        info: LevelInfo::ground(),
        baked,
        foreground: None,
    }]
}

/// Levels with these background images and no foregrounds.
fn named(files: &[&str]) -> Vec<LevelImages> {
    files
        .iter()
        .map(|f| LevelImages {
            background: (*f).into(),
            foreground: None,
        })
        .collect()
}

fn images() -> Vec<LevelImages> {
    vec![LevelImages {
        background: "crypt.png".into(),
        foreground: None,
    }]
}

fn baked() -> Baked {
    Baked {
        image: DecodedImage {
            width: 1000,
            height: 800,
            rgba: Vec::new(),
        },
        pixels_per_cell: 100,
        missing: Vec::new(),
    }
}

fn scene() -> Scene {
    let mut s = Scene::new(
        SceneId(1),
        "Crypt",
        Grid::default(),
        Point::new(10.0, 8.0),
        vec![],
    );
    s.walls.push(Wall {
        id: WallId(1),
        points: vec![Point::new(0.0, 0.0), Point::new(4.0, 0.0)],
        blocks: Blocking::TERRAIN,
        levels: Vec::new(),
        style: None,
        thickness: None,
        shadow: false,
        one_way: None,
        proximity: None,
        opaque: Opaque::default(),
    });
    for (id, span, kind, state) in [
        (1, (0.25, 0.5), DoorKind::Secret, DoorState::Locked),
        (2, (0.75, 1.0), DoorKind::Window, DoorState::Closed),
    ] {
        s.doors.push(Door {
            id: DoorId(id),
            wall: WallId(1),
            segment: 0,
            span,
            kind,
            state,
            art: None,
            animation: Default::default(),
            sound: None,
            opaque: Opaque::default(),
        });
    }
    s.lights
        .push(Light::torch(LightId(1), Point::new(2.0, 2.0)));
    s
}

/// The whole scene document, against `tests/golden/foundry-scene.json`
/// (docs/testing-strategy.md, "Export").
#[test]
fn the_scene_document_matches_the_golden_file() {
    let mut s = scene();
    s.fluids.push(Fluid {
        id: FluidId(1),
        layer: None,
        kind: FluidKind::Water,
        polygon: vec![
            Point::new(6.0, 4.0),
            Point::new(9.0, 4.0),
            Point::new(9.0, 7.0),
        ],
        holes: Vec::new(),
        depth: 1.0,
        flow: None,
        gameplay: FluidKind::Water.default_gameplay(),
        opaque: Opaque::default(),
    });
    let doc = foundry(&s, &one(baked()), &images(), &DoorTextures::new());
    let text = serde_json::to_string_pretty(&doc).unwrap() + "\n";
    assert_golden(Path::new("tests/golden/foundry-scene.json"), &text);
}

#[test]
fn walls_are_split_into_door_and_window_pieces() {
    let doc = foundry(&scene(), &one(baked()), &images(), &DoorTextures::new());
    let walls = doc["walls"].as_array().unwrap();
    assert_eq!(walls.len(), 4, "wall, secret door, wall, window");
    assert_eq!(walls[0]["c"], json!([0.0, 0.0, 100.0, 0.0]));
    assert_eq!(walls[0]["sight"], 10, "terrain wall: limited sight");
    assert_eq!(
        (walls[1]["door"].clone(), walls[1]["ds"].clone()),
        (json!(2), json!(2))
    );
    assert_eq!(walls[3]["sight"], 0, "windows let sight through");
    assert_eq!(walls[3]["move"], 20);
    assert_eq!(walls[3]["door"], 0);
}

/// Whether Foundry's vision sweep keeps the one-way wall `w` for a source
/// at `origin` (px): `ClockwiseSweepPolygon` drops it when
/// `Edge#orientPoint(origin)` (`orient2dFast` < 0: 1, else 2) is its `dir`.
fn foundry_blocks(w: &serde_json::Value, origin: (f64, f64)) -> bool {
    let c: Vec<f64> = (0..4).map(|i| w["c"][i].as_f64().unwrap()).collect();
    let (x, y) = origin;
    let orient = (c[1] - y) * (c[2] - x) - (c[0] - x) * (c[3] - y);
    assert_ne!(orient, 0.0, "on the wall's line");
    let side = if orient < 0.0 { 1 } else { 2 };
    w["dir"].as_u64().is_some_and(|d| d == 0 || d != side)
}

#[test]
fn one_way_and_proximity_walls_keep_their_senses_in_foundry() {
    use mapsloth_domain::wall::{OneWay, Proximity, ProximityMode};
    let mut s = scene();
    // The first wall piece runs from (0, 0) to (100, 0) px: left to right.
    s.walls[0].one_way = Some(OneWay::Left);
    s.walls[0].proximity = Some(Proximity {
        mode: ProximityMode::Near,
        distance: 2.0,
    });
    let doc = foundry(&s, &one(baked()), &images(), &DoorTextures::new());
    let w = &doc["walls"][0];
    assert_eq!(w["c"], json!([0.0, 0.0, 100.0, 0.0]));
    // Left on the map is north (y down): blocked from there, seen through
    // from the south, as Foundry decides it.
    assert!(foundry_blocks(w, (50.0, -50.0)), "from the north");
    assert!(!foundry_blocks(w, (50.0, 50.0)), "from the south");
    assert_eq!(w["sight"], 30, "passed up close");
    assert_eq!(w["threshold"]["sight"], 10.0, "2 cells of 5 ft");
    assert_eq!(
        (w["light"].clone(), w["threshold"]["light"].clone()),
        (json!(30), json!(10.0))
    );
    assert_eq!(w["move"], 20, "movement isn't a sense with a threshold");
    s.walls[0].one_way = Some(OneWay::Right);
    s.walls[0].proximity = Some(Proximity {
        mode: ProximityMode::Far,
        distance: 2.0,
    });
    let doc = foundry(&s, &one(baked()), &images(), &DoorTextures::new());
    assert!(
        foundry_blocks(&doc["walls"][0], (50.0, 50.0)),
        "from the south"
    );
    assert!(
        !foundry_blocks(&doc["walls"][0], (50.0, -50.0)),
        "from the north"
    );
    assert_eq!(doc["walls"][0]["sight"], 40, "passed from afar");
}

#[test]
fn a_doors_sound_goes_to_its_foundry_door() {
    use mapsloth_domain::door::DoorSound;
    let mut s = scene();
    s.doors[0].sound = Some(DoorSound::WoodCreaky);
    s.doors[1].sound = Some(DoorSound::Metal);
    let doc = foundry(&s, &one(baked()), &images(), &DoorTextures::new());
    let walls = doc["walls"].as_array().unwrap();
    assert_eq!(walls[1]["doorSound"], "woodCreaky");
    assert!(
        walls[3].get("doorSound").is_none(),
        "a window is a wall in Foundry: no door sound"
    );
}

#[test]
fn a_doubled_wall_gets_the_gap_but_not_a_second_door() {
    let mut s = scene();
    s.walls.push(Wall {
        id: WallId(2),
        points: vec![Point::new(4.0, 0.0), Point::new(0.0, 0.0)],
        blocks: Blocking::WALL,
        levels: Vec::new(),
        style: None,
        thickness: None,
        shadow: false,
        one_way: None,
        proximity: None,
        opaque: Opaque::default(),
    });
    let doc = foundry(&s, &one(baked()), &images(), &DoorTextures::new());
    let walls = doc["walls"].as_array().unwrap();
    let doors = walls.iter().filter(|w| w["door"] != 0).count();
    assert_eq!(doors, 1, "the secret door once");
    // The copy's pieces between the openings are the original's:
    // written once, so the walls stay wall, door, wall, window.
    assert_eq!(walls.len(), 4, "{walls:?}");
}

#[test]
fn a_wall_drawn_twice_is_written_once() {
    let mut s = scene();
    s.doors.clear();
    let copy = Wall {
        id: WallId(2),
        ..s.walls[0].clone()
    };
    s.walls.push(copy);
    let doc = foundry(&s, &one(baked()), &images(), &DoorTextures::new());
    assert_eq!(doc["walls"].as_array().unwrap().len(), 1);
}

#[test]
fn what_is_drawn_upstairs_becomes_a_surface_with_walls_at_its_edges() {
    use mapsloth_application::{
        document::{Document, new_scene},
        levels as levels_of,
        ports::SequentialIdGenerator,
    };
    let mut ids = SequentialIdGenerator::default();
    let mut doc = Document::new(new_scene(&mut ids));
    levels_of::add_level(doc.editor_mut(), &mut ids, "Roofs").unwrap();
    let scene = doc.scene().clone();
    // Upstairs a roof is drawn at cells (1, 1)–(3, 3) of a 10 × 8 map;
    // the rest is see-through.
    let (w, h) = (1000u32, 800u32);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 100..300 {
        for x in 100..300 {
            rgba[((y * w + x) * 4 + 3) as usize] = 255;
        }
    }
    let roof = Baked {
        image: DecodedImage {
            width: w,
            height: h,
            rgba,
        },
        ..baked()
    };
    let infos = scene.levels();
    let levels = vec![
        LevelBake {
            info: infos[0].clone(),
            baked: baked(),
            foreground: None,
        },
        LevelBake {
            info: infos[1].clone(),
            baked: roof,
            foreground: None,
        },
    ];
    let doc = foundry(
        &scene,
        &levels,
        &named(&["a.png", "b.png"]),
        &DoorTextures::new(),
    );
    let surfaces: Vec<&Value> = doc["regions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["behaviors"][0]["type"] == "defineSurface")
        .collect();
    assert_eq!(surfaces.len(), 1);
    let surface = surfaces[0];
    let (ground, upper) = (&levels[0].info, &levels[1].info);
    assert_eq!(
        surface["elevation"],
        json!({ "bottom": ground.elevation, "top": upper.elevation, "topInclusive": false })
    );
    assert_eq!(
        surface["levels"],
        json!([level_doc_id(ground.id), level_doc_id(upper.id)])
    );
    assert_eq!(surface["behaviors"][0]["system"]["placement"], "top");
    let points: Vec<f64> = surface["shapes"][0]["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    let (lo, hi) = points
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), &v| (a.min(v), b.max(v)));
    assert!(
        (lo - 100.0).abs() <= 15.0 && (hi - 300.0).abs() <= 15.0,
        "{lo}..{hi}"
    );
    // Its edges stop movement upstairs only; sight passes.
    let edges: Vec<&Value> = doc["walls"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|w| w["levels"] == json!([level_doc_id(upper.id)]))
        .collect();
    assert!(edges.len() >= 4, "{} edge walls", edges.len());
    assert!(edges.iter().all(|w| w["move"] == 20 && w["sight"] == 0));
}

#[test]
fn foregrounds_are_written_next_to_their_level() {
    let root = std::env::temp_dir().join(format!("mapsloth-foundry-{}", std::process::id()));
    // An export folder, as the export dialog makes it.
    let dir = root.join("crypt");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("crypt.json");
    let small = || Baked {
        image: DecodedImage {
            width: 2,
            height: 2,
            rgba: vec![0; 16],
        },
        pixels_per_cell: 1,
        missing: Vec::new(),
    };
    let mut levels = one(small());
    levels[0].foreground = Some(small());
    FoundryExporter::default()
        .export(&scene(), &levels, &path)
        .unwrap();
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    // Found once the folder is copied into Foundry's Data/mapsloth/.
    assert_eq!(
        doc["levels"][0]["foreground"]["src"],
        "mapsloth/crypt/crypt-foreground.png"
    );
    assert_eq!(
        doc["levels"][0]["background"]["src"],
        "mapsloth/crypt/crypt.png"
    );
    assert!(dir.join("crypt-foreground.png").exists());
    assert!(FoundryExporter::default().split_overhead());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn scene_settings_and_lights_use_foundry_units() {
    let doc = foundry(&scene(), &one(baked()), &images(), &DoorTextures::new());
    assert_eq!(doc["grid"]["size"], 100);
    assert_eq!(doc["grid"]["distance"], 5.0);
    assert!(
        doc.get("background").is_none(),
        "no pre-levels background, which v14 would migrate into one empty level"
    );
    assert_eq!(doc["_stats"]["coreVersion"], FOUNDRY_CORE_VERSION);
    assert_eq!(doc["levels"][0]["background"]["src"], "crypt.png");
    let light = &doc["lights"][0];
    assert_eq!(
        (light["x"].clone(), light["y"].clone()),
        (json!(200.0), json!(200.0))
    );
    assert_eq!(light["config"]["dim"], 40.0, "8 cells × 5 ft");
    assert_eq!(light["config"]["color"], "#ffb060");
    assert_eq!(
        (light["config"]["angle"].clone(), light["rotation"].clone()),
        (json!(360.0), json!(0.0)),
        "all around"
    );
}

#[test]
fn a_lights_animation_goes_to_foundry() {
    use mapsloth_domain::light::{LightAnimation, LightAnimationKind};
    let mut s = scene();
    let doc = foundry(&s, &one(baked()), &images(), &DoorTextures::new());
    assert!(
        doc["lights"][0]["config"]["animation"]["type"].is_null(),
        "steady"
    );
    s.lights[0].animation = Some(LightAnimation {
        kind: LightAnimationKind::Flame,
        speed: 3,
        intensity: 7,
    });
    let doc = foundry(&s, &one(baked()), &images(), &DoorTextures::new());
    assert_eq!(
        doc["lights"][0]["config"]["animation"],
        json!({ "type": "flame", "speed": 3, "intensity": 7 })
    );
}

#[test]
fn a_directional_light_keeps_its_beam_in_foundry() {
    let mut s = scene();
    s.lights[0].angle = 60.0;
    s.lights[0].rotation = 270.0;
    let doc = foundry(&s, &one(baked()), &images(), &DoorTextures::new());
    let light = &doc["lights"][0];
    assert_eq!(light["config"]["angle"], 60.0);
    assert_eq!(
        light["rotation"], 270.0,
        "pointing right, as Foundry turns lights"
    );
}

#[test]
fn fluids_become_regions_with_holes_and_tags() {
    let mut s = scene();
    let square = |x: f64, y: f64, d: f64| {
        vec![
            Point::new(x, y),
            Point::new(x + d, y),
            Point::new(x + d, y + d),
            Point::new(x, y + d),
        ]
    };
    s.fluids.push(Fluid {
        id: FluidId(1),
        layer: None,
        kind: FluidKind::Swamp,
        polygon: square(0.0, 0.0, 4.0),
        holes: vec![square(1.0, 1.0, 1.0)],
        depth: 0.5,
        flow: None,
        gameplay: FluidKind::Swamp.default_gameplay(),
        opaque: Opaque::default(),
    });
    let doc = foundry(&s, &one(baked()), &images(), &DoorTextures::new());
    let region = &doc["regions"][0];
    assert_eq!(region["name"], "Swamp");
    assert_eq!(
        region["shapes"][0]["points"],
        json!([0.0, 0.0, 400.0, 0.0, 400.0, 400.0, 0.0, 400.0])
    );
    assert_eq!(region["shapes"][1]["hole"], true);
    assert_eq!(
        region["flags"]["mapsloth"]["gameplay"][0],
        "difficult-terrain"
    );
}

#[test]
fn levels_become_foundry_levels_with_walls_and_lights_on_them() {
    let mut s = scene();
    let upper = LevelInfo {
        id: LevelId(0xab),
        name: "Upper floor".into(),
        elevation: 10.0,
        height: 10.0,
    };
    s.walls[0].levels = vec![upper.id];
    let levels = vec![
        LevelBake {
            info: LevelInfo::ground(),
            baked: baked(),
            foreground: None,
        },
        LevelBake {
            info: upper.clone(),
            baked: baked(),
            foreground: None,
        },
    ];
    let images = named(&["crypt-1.png", "crypt-2.png"]);
    let doc = foundry(&s, &levels, &images, &DoorTextures::new());
    let fl = doc["levels"].as_array().unwrap();
    assert_eq!(fl.len(), 2);
    assert_eq!(fl[1]["name"], "Upper floor");
    assert_eq!(fl[1]["elevation"], json!({ "bottom": 10.0, "top": 20.0 }));
    assert_eq!(fl[1]["background"]["src"], "crypt-2.png");
    assert!(fl[1]["foreground"]["src"].is_null(), "no overhead art");
    assert_eq!(
        fl[1]["visibility"]["levels"],
        json!(["0000000000000000"]),
        "the upper floor looks down onto the ground"
    );
    assert_eq!(
        fl[0]["visibility"]["levels"],
        json!([]),
        "the ground doesn't show what is above it (ADR-0052)"
    );
    assert_eq!(
        doc["initialLevel"], "0000000000000000",
        "opens on the ground"
    );
    assert_eq!(
        doc["walls"][0]["levels"],
        json!(["00000000000000ab"]),
        "upper floor only"
    );
    assert_eq!(
        doc["lights"][0]["levels"],
        json!(["0000000000000000", "00000000000000ab"]),
        "no level set: every level"
    );
}

#[test]
fn foundry_orders_levels_by_elevation_whatever_the_list_order() {
    // Listed cellar, roof, ground: the ground's floor was moved after the
    // roof was added.
    let level = |id, name: &str, elevation| LevelBake {
        info: LevelInfo {
            id: LevelId(id),
            name: name.into(),
            elevation,
            height: 10.0,
        },
        baked: baked(),
        foreground: None,
    };
    let levels = vec![
        level(1, "Cellar", -10.0),
        level(2, "Roof", 10.0),
        level(3, "Ground", 0.0),
    ];
    let images = named(&["a.png", "b.png", "c.png"]);
    let doc = foundry(&scene(), &levels, &images, &DoorTextures::new());
    let sorts: Vec<(String, u64)> = doc["levels"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| {
            (
                l["name"].as_str().unwrap().to_string(),
                l["sort"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        sorts,
        [
            ("Cellar".to_string(), 0),
            ("Roof".to_string(), 2),
            ("Ground".to_string(), 1)
        ]
    );
}

#[test]
fn darkness_sets_the_scene_environment_so_lights_show() {
    let mut s = scene();
    s.darkness = 0.7;
    let doc = foundry(&s, &one(baked()), &images(), &DoorTextures::new());
    assert_eq!(doc["environment"]["darknessLevel"], 0.7);
    assert_eq!(doc["environment"]["globalLight"]["enabled"], false);
}

#[test]
fn a_broken_door_is_a_gap_and_a_broken_window_lets_sound_through() {
    let mut s = scene();
    let count = |s: &Scene| {
        foundry(s, &one(baked()), &images(), &DoorTextures::new())["walls"]
            .as_array()
            .unwrap()
            .len()
    };
    let before = count(&s);
    s.doors[0].state = DoorState::Broken;
    assert_eq!(count(&s), before - 1, "no wall where the door was");
    s.doors[1].state = DoorState::Broken;
    let doc = foundry(&s, &one(baked()), &images(), &DoorTextures::new());
    let window = doc["walls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["move"] == 20 && w["sight"] == 0)
        .expect("the window still keeps tokens out");
    assert_eq!(window["sound"], 0);
}

#[test]
fn doors_with_an_image_become_animated_foundry_doors() {
    use mapsloth_domain::door::{DoorAnimation, Hinge, OpenStyle};
    let art =
        |n: u8| ContentHash::parse(&format!("sha256-{}", format!("{n:02x}").repeat(32))).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("crypt");
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("crypt.json");
    let mut s = scene();
    // The secret door slides open as two leaves; the window keeps its
    // image baked in (Foundry's windows aren't doors).
    s.doors[0].art = Some(art(9));
    s.doors[0].animation = DoorAnimation {
        style: OpenStyle::Slide,
        double: true,
        ..DoorAnimation::default()
    };
    s.doors[1].art = Some(art(8));
    let image = DoorImage {
        asset: art(9),
        image: DecodedImage {
            width: 2,
            height: 1,
            rgba: vec![0; 8],
        },
        pixels_per_cell: 50.0,
    };
    let mut b = baked();
    b.image = DecodedImage {
        width: 2,
        height: 1,
        rgba: vec![0; 8],
    };
    FoundryExporter::default()
        .export_separate(&s, &one(b.clone()), &doors(vec![image.clone()]), &path)
        .unwrap();
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let walls = doc["walls"].as_array().unwrap();
    let file = "crypt-door-090909090909.png";
    assert_eq!(
        walls[1]["animation"],
        json!({
            "type": "slide",
            "texture": format!("mapsloth/crypt/{file}"),
            "double": true,
            "direction": 1,
        })
    );
    assert_eq!(walls[1]["flags"]["core"]["textureGridSize"], 50.0);
    assert!(walls[3].get("animation").is_none(), "windows stay baked");
    assert!(folder.join(file).exists(), "the image is written");
    // As JPEG, see-through images are WebP; the scene names what's there.
    let jpeg = FoundryExporter::default()
        .with_images(ImageFormat::Jpeg)
        .unwrap();
    let other = dir.path().join("small/small.json");
    std::fs::create_dir_all(other.parent().unwrap()).unwrap();
    jpeg.export_separate(&s, &one(b), &doors(vec![image]), &other)
        .unwrap();
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(&other).unwrap()).unwrap();
    let mut named = vec![doc["walls"][1]["animation"]["texture"].clone()];
    for level in doc["levels"].as_array().unwrap() {
        named.push(level["background"]["src"].clone());
    }
    let listed = jpeg.files(&s, &other);
    for src in named {
        let name = src.as_str().unwrap().trim_start_matches("mapsloth/small/");
        assert!(!name.ends_with(".png"), "{name}");
        let written = other.with_file_name(name);
        assert!(written.exists(), "{name}");
        assert!(listed.contains(&written), "{name} is asked about");
    }
    let listed = FoundryExporter::default().files(&s, &path);
    assert!(listed.contains(&folder.join(file)));
    assert_eq!(
        listed
            .iter()
            .filter(|f| f.to_string_lossy().contains("-door-"))
            .count(),
        1,
        "only the animated door's image"
    );
    assert!(FoundryExporter::default().animates_doors());
    // Hinged at its end, swinging to the right seen from its start: Foundry
    // gets the wall from the end on, swinging the other way (ADR-0069).
    let ends = walls[1]["c"].clone();
    s.doors[0].animation = DoorAnimation {
        style: OpenStyle::Swing,
        hinge: Hinge::End,
        ..DoorAnimation::default()
    };
    let mut b = baked();
    b.image = image_again().image;
    FoundryExporter::default()
        .export_separate(&s, &one(b), &doors(vec![image_again()]), &path)
        .unwrap();
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let door = &doc["walls"][1];
    assert_eq!(
        door["c"],
        json!([ends[2], ends[3], ends[0], ends[1]]),
        "from the hinge on"
    );
    assert_eq!(door["animation"]["direction"], -1);
}

/// Door images and nothing else sent apart.
fn doors(doors: Vec<DoorImage>) -> SeparateArt {
    SeparateArt {
        doors,
        ..SeparateArt::default()
    }
}

/// The door image of `doors_with_an_image_become_animated_foundry_doors`.
fn image_again() -> DoorImage {
    DoorImage {
        asset: ContentHash::parse(&format!("sha256-{}", "09".repeat(32))).unwrap(),
        image: DecodedImage {
            width: 2,
            height: 1,
            rgba: vec![0; 8],
        },
        pixels_per_cell: 50.0,
    }
}

#[test]
fn export_writes_the_json_and_the_background() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("crypt.json");
    let mut b = baked();
    b.image = DecodedImage {
        width: 2,
        height: 1,
        rgba: vec![0; 8],
    };
    FoundryExporter::default()
        .export(&scene(), &one(b), &path)
        .unwrap();
    assert!(dir.path().join("crypt.png").exists());
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(doc["name"], "Crypt");
}
#[test]
fn portals_become_change_level_and_teleport_regions() {
    let mut s = scene();
    let upper = LevelInfo {
        id: LevelId(0xab),
        name: "Upper floor".into(),
        elevation: 10.0,
        height: 10.0,
    };
    let area = |x: f64| Rect::spanning(Point::new(x, 1.0), Point::new(x + 1.0, 2.0));
    let anchor = |id: u128, x: f64, level: Option<LevelId>| Anchor {
        id: AnchorId(id),
        rect: area(x),
        facing: 0.0,
        level,
        art: None,
    };
    let portal = |id: u128, target: Target| Portal {
        id: PortalId(id),
        label: format!("P{id}"),
        anchor: anchor(id * 10, 1.0, None),
        target,
        bidirectional: true,
        trigger: Trigger::Enter,
        elevation_change: 0.0,
        active: true,
        levels: vec![LevelId(0)],
        opaque: Opaque::default(),
    };
    s.portals = vec![
        portal(1, Target::Here(anchor(11, 1.0, Some(upper.id)))),
        portal(2, Target::Here(anchor(21, 5.0, None))),
    ];
    let levels = vec![
        LevelBake {
            info: LevelInfo::ground(),
            baked: baked(),
            foreground: None,
        },
        LevelBake {
            info: upper,
            baked: baked(),
            foreground: None,
        },
    ];
    let doc = foundry(
        &s,
        &levels,
        &named(&["a.png", "b.png"]),
        &DoorTextures::new(),
    );
    let regions = doc["regions"].as_array().unwrap();
    let stairs = &regions[0];
    assert_eq!(stairs["behaviors"][0]["type"], "changeLevel");
    assert_eq!(
        stairs["levels"],
        json!(["0000000000000000", "00000000000000ab"])
    );
    assert_eq!(
        stairs["elevation"],
        json!({ "bottom": 0.0, "top": 20.0, "topInclusive": false }),
        "from the lower level's bottom to the upper one's top"
    );
    let (from, to) = (&regions[1], &regions[2]);
    let scene_id = doc["_id"].as_str().unwrap();
    assert_eq!(from["behaviors"][0]["type"], "teleportToken");
    assert_eq!(
        from["behaviors"][0]["system"]["destinations"][0],
        format!("Scene.{scene_id}.Region.{}", to["_id"].as_str().unwrap())
    );
    assert_eq!(
        to["behaviors"][0]["system"]["destinations"][0],
        format!("Scene.{scene_id}.Region.{}", from["_id"].as_str().unwrap()),
        "both ways"
    );
    assert_eq!(regions.len(), 3);
}

#[test]
fn the_files_it_lists_are_the_files_it_writes() {
    let root = std::env::temp_dir().join(format!("mapsloth-foundry-files-{}", std::process::id()));
    let dir = root.join("crypt");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("crypt.json");
    let small = || Baked {
        image: DecodedImage {
            width: 2,
            height: 2,
            rgba: vec![0; 16],
        },
        pixels_per_cell: 1,
        missing: Vec::new(),
    };
    let mut s = scene();
    let upper = LevelInfo {
        id: LevelId(0xab),
        name: "Upper floor".into(),
        elevation: 10.0,
        height: 10.0,
    };
    s.other_levels.push(Level {
        info: upper.clone(),
        layers: Vec::new(),
        objects: Vec::new(),
        fills: Vec::new(),
        terrain: None,
        paints: Vec::new(),
        fluids: Vec::new(),
        paths: Vec::new(),
        opaque: Opaque::default(),
    });
    let levels: Vec<LevelBake> = s
        .levels()
        .into_iter()
        .map(|info| LevelBake {
            info: info.clone(),
            baked: small(),
            foreground: None,
        })
        .collect();
    FoundryExporter::default()
        .export(&s, &levels, &path)
        .unwrap();
    let mut written: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    written.sort();
    let mut listed = FoundryExporter::default().files(&s, &path);
    listed.sort();
    assert_eq!(listed, written);
    assert_eq!(listed.len(), 3, "the JSON and one image per level");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn every_piece_of_a_one_way_wall_blocks_from_its_side_even_a_reversed_door() {
    use mapsloth_domain::{door::Hinge, wall::OneWay};
    let mut s = scene();
    // Runs east, left is north; the door Foundry draws hinges at its far
    // end, so Foundry gets that piece's ends the other way round (ADR-0069).
    s.walls[0].one_way = Some(OneWay::Left);
    let art = ContentHash::parse(&format!("sha256-{}", "0a".repeat(32))).unwrap();
    s.doors[0].kind = DoorKind::Door;
    s.doors[0].art = Some(art.clone());
    s.doors[0].animation.hinge = Hinge::End;
    let textures = DoorTextures::from([(art, ("door.webp".to_string(), 50.0))]);
    let doc = foundry(&s, &one(baked()), &images(), &textures);
    let walls = doc["walls"].as_array().unwrap();
    assert_eq!(walls.len(), 4, "wall, door, wall, window");
    assert_eq!(
        walls[1]["c"],
        json!([200.0, 0.0, 100.0, 0.0]),
        "the door's ends swapped"
    );
    for w in walls {
        let x = (w["c"][0].as_f64().unwrap() + w["c"][2].as_f64().unwrap()) / 2.0;
        assert!(foundry_blocks(w, (x, -50.0)), "from the north: {w}");
        assert!(!foundry_blocks(w, (x, 50.0)), "not from the south: {w}");
    }
}

#[test]
fn a_bent_one_way_wall_blocks_from_the_same_side_on_every_segment() {
    use mapsloth_domain::wall::OneWay;
    let mut s = scene();
    s.doors.clear();
    // East, then south: its left is north, then east (y down).
    s.walls[0].points = vec![
        Point::new(0.0, 0.0),
        Point::new(4.0, 0.0),
        Point::new(4.0, 4.0),
    ];
    s.walls[0].one_way = Some(OneWay::Left);
    let doc = foundry(&s, &one(baked()), &images(), &DoorTextures::new());
    let walls = doc["walls"].as_array().unwrap();
    assert!(foundry_blocks(&walls[0], (200.0, -50.0)));
    assert!(
        !foundry_blocks(&walls[0], (200.0, 50.0)),
        "the inside corner"
    );
    assert!(foundry_blocks(&walls[1], (450.0, 200.0)));
    assert!(
        !foundry_blocks(&walls[1], (350.0, 200.0)),
        "the inside corner"
    );
}

#[test]
fn tiles_are_written_with_their_images() {
    use mapsloth_application::tiles::{Tile, TileImage, look_key};
    use mapsloth_domain::{
        geometry::Transform,
        id::{LayerId, ObjectId},
        scene::{Layer, LayerKind, PlacedObject},
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("crypt").join("crypt.json");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut s = scene();
    s.layers
        .push(Layer::new(LayerId(7), "Secrets", LayerKind::Gm));
    let chest = PlacedObject {
        id: ObjectId(5),
        layer: LayerId(7),
        asset: ContentHash::parse(&format!("sha256-{}", "ab".repeat(32))).unwrap(),
        transform: Transform::at(Point::new(2.0, 3.0)),
        appearance: Default::default(),
        clip: None,
        opaque: Opaque::default(),
    };
    s.objects.push(chest.clone());
    let key = look_key(&chest);
    let art = SeparateArt {
        tiles: vec![Tile {
            object: ObjectId(5),
            level: LevelInfo::ground().id,
            key: key.clone(),
            center: Point::new(2.0, 3.0),
            size: Point::new(2.0, 1.0),
            rotation: 45.0,
            mirror: true,
            alpha: 0.8,
            hidden: true,
            sort: 0,
        }],
        tile_images: vec![TileImage {
            key: key.clone(),
            image: DecodedImage {
                width: 2,
                height: 1,
                rgba: vec![255; 8],
            },
        }],
        ..SeparateArt::default()
    };
    let mut b = baked();
    b.image.rgba = vec![0; (b.image.width * b.image.height * 4) as usize];
    FoundryExporter::default()
        .export_separate(&s, &one(b), &art, &path)
        .unwrap();
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let file = format!("crypt-tile-{key}.png");
    assert_eq!(
        doc["tiles"][0],
        json!({
            "x": 100.0, "y": 250.0, "width": 200.0, "height": 100.0, "rotation": 45.0,
            "texture": { "src": format!("mapsloth/crypt/{file}"), "scaleX": -1, "scaleY": 1 },
            "alpha": 0.8, "hidden": true, "elevation": 0.0,
            "levels": [level_doc_id(LevelInfo::ground().id)], "sort": 0,
        })
    );
    assert!(path.with_file_name(&file).exists(), "the image is written");
    assert!(
        FoundryExporter::default()
            .files(&s, &path)
            .contains(&path.with_file_name(&file)),
        "and listed before exporting"
    );
    assert!(
        FoundryExporter::default().takes_tiles() && FoundryExporter::default().vtt_data().tiles
    );
}

#[test]
fn the_map_file_goes_beside_the_scene_and_is_asked_about() {
    let root = std::env::temp_dir().join(format!("mapsloth-foundry-copy-{}", std::process::id()));
    let path = root.join("crypt").join("crypt.json");
    let copy = root.join("crypt").join("crypt.slothmap");
    assert_eq!(
        FoundryExporter::default().map_copy(&path),
        Some(copy.clone())
    );
    let s = scene();
    assert!(
        !FoundryExporter::default().files(&s, &path).contains(&copy),
        "the exporter doesn't write it itself"
    );
    std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
    std::fs::write(&copy, "earlier").unwrap();
    assert_eq!(
        mapsloth_plugin_api::existing_export_files(&FoundryExporter::default(), &s, &path),
        vec![copy],
        "an earlier copy is replaced only after asking"
    );
    let _ = std::fs::remove_dir_all(root);
}
