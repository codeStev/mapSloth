//! The importer against a synthetic Dungeondraft map and a fake library.

use std::path::Path;

use mapsloth_application::ports::{
    AssetError, AssetFacets, AssetLocation, AssetQuery, AssetSummary, ImportReport, PackInfo,
    SequentialIdGenerator,
};
use mapsloth_application::progress::Progress;
use serde_json::json;

use mapsloth_domain::fill::Fill;

use super::*;

fn hash(n: u8) -> ContentHash {
    ContentHash::parse(&format!("sha256-{}", format!("{n:02x}").repeat(32))).unwrap()
}

/// Knows pack `FA1` with a well (2 × 1 cells), a door (1 cell wide) and a
/// window texture; everything else is missing.
struct OneAssetLibrary;

impl AssetLibrary for OneAssetLibrary {
    fn import(&mut self, _: &Path, _: &mut Progress<'_>) -> Result<ImportReport, AssetError> {
        unimplemented!()
    }
    fn packs(&self) -> Result<Vec<PackInfo>, AssetError> {
        Ok(Vec::new())
    }
    fn denies_third_party(&self, _: &Path) -> Result<Option<String>, AssetError> {
        Ok(None)
    }
    fn search(&self, _: &AssetQuery) -> Result<Vec<AssetSummary>, AssetError> {
        Ok(Vec::new())
    }
    fn count(&self, _: &AssetQuery) -> Result<usize, AssetError> {
        Ok(0)
    }
    fn facets(&self, _: &AssetQuery) -> Result<AssetFacets, AssetError> {
        Ok(AssetFacets::default())
    }
    fn asset(&self, h: &ContentHash) -> Result<Option<AssetSummary>, AssetError> {
        let (width, height) = if *h == hash(1) {
            (512, 256)
        } else {
            (256, 256)
        };
        Ok(Some(AssetSummary {
            hash: h.clone(),
            name: String::new(),
            category: "objects".into(),
            pack: "FA1".into(),
            width,
            height,
            colorable: false,
            wall_mounted: false,
            tintable: false,
        }))
    }
    fn find(&self, pack: &str, path: &str) -> Result<Option<ContentHash>, AssetError> {
        Ok(match (pack, path) {
            ("FA1", "textures/objects/Well.webp") => Some(hash(1)),
            ("FA1", "textures/portals/Door.webp") => Some(hash(2)),
            ("FA1", "textures/portals/Window_A.webp") => Some(hash(3)),
            ("FA1", "textures/tilesets/Stone.webp") => Some(hash(4)),
            ("FA1", "textures/terrain/Grass.png") => Some(hash(5)),
            ("FA1", "textures/walls/Stone.png") => Some(hash(6)),
            ("FA1", "textures/roofs/Slate/tiles.png") => Some(hash(7)),
            ("FA1", "textures/roofs/Slate/ridge.png") => Some(hash(8)),
            _ => None,
        })
    }
    fn read(&self, _: &ContentHash) -> Result<Vec<u8>, AssetError> {
        unimplemented!()
    }
    fn locations(&self, _: &ContentHash) -> Result<Vec<AssetLocation>, AssetError> {
        unimplemented!()
    }
}

fn level() -> Value {
    let splat: Vec<String> = (0..2 * 4 * 4)
        .flat_map(|i| {
            if i % 2 == 0 {
                [255, 0, 0, 0]
            } else {
                [0, 255, 0, 0]
            }
        })
        .map(|b: i32| b.to_string())
        .collect();
    json!({
        "objects": [
            { "position": "Vector2( 512, 256 )", "rotation": std::f64::consts::FRAC_PI_2, "scale": "Vector2( 1, 1 )",
              "mirror": true, "texture": "res://packs/FA1/textures/objects/Well.webp", "layer": 900,
              "custom_color": "ff3a5f2b" },
            { "position": "Vector2( 256, 256 )", "rotation": 0, "scale": "Vector2( 2, 2 )",
              "mirror": false, "texture": "res://packs/FA1/textures/objects/Well.webp", "layer": 100 },
            { "position": "Vector2( 0, 0 )", "rotation": 0, "scale": "Vector2( 1, 1 )",
              "mirror": false, "texture": "res://packs/XX/textures/objects/Gone.webp", "layer": 100 }
        ],
        "walls": [{
            "points": "PoolVector2Array( 0, 0, 1024, 0, 1024, 1024 )", "loop": false, "shadow": true,
            "texture": "res://packs/FA1/textures/walls/Stone.png",
            "portals": [
                { "position": "Vector2( 512, 0 )", "texture": "res://packs/FA1/textures/portals/Door.webp",
                  "closed": false, "point_index": 0 },
                { "position": "Vector2( 1024, 512 )", "texture": "res://packs/FA1/textures/portals/Window_A.webp",
                  "closed": true, "point_index": 1 }
            ]
        }],
        "patterns": [{ "points": "PoolVector2Array( 0, 0, 512, 0, 512, 256 )", "color": "ffffffff",
                       "texture": "res://packs/FA1/textures/tilesets/Stone.webp" },
                     // Moved, stretched and turned like a Godot node.
                     { "points": "PoolVector2Array( 512, 0, 768, 0, 768, 256 )", "color": "ffffffff",
                       "position": "Vector2( -256, 0 )", "scale": "Vector2( 1, 2 )",
                       "shape_rotation": "0",
                       "texture": "res://packs/FA1/textures/tilesets/Stone.webp" }],
        "terrain": { "enabled": true, "texture_1": "res://packs/FA1/textures/terrain/Grass.png",
                     "texture_2": "res://textures/terrain/terrain_dirt.png",
                     "splat": format!("PoolByteArray( {} )", splat.join(", ")) },
        "water": { "tree": { "polygon": "PoolVector2Array(  )", "children": [{
            "polygon": "PoolVector2Array( 0, 0, 512, 0, 512, 512, 0, 512 )",
            "children": [{ "polygon": "PoolVector2Array( 128, 128, 256, 128, 256, 256 )" }]
        }]}},
        "lights": [{ "position": "Vector2( 256, 128 )", "range": 6, "intensity": 0.5, "color": "ff112233" }],
        "roofs": { "shade": true, "shade_contrast": 0.5, "sun_direction": 90, "roofs": [{
            "position": "Vector2( 0, 0 )", "rotation": 0, "scale": "Vector2( 1, 1 )",
            "points": "PoolVector2Array( 0, 256, 512, 256 )", "width": 128, "type": 0,
            "texture": "res://packs/FA1/textures/roofs/Slate/tiles.png" }] },
        "texts": [],
        "cave": { "bitmap": "PoolByteArray( 0, 0 )" }
    })
}

fn map() -> Value {
    let upper = json!({
        "label": "Attic",
        "walls": [{ "points": "PoolVector2Array( 0, 0, 256, 0 )", "loop": false, "portals": [] }]
    });
    json!({ "world": { "width": 2, "height": 1, "levels": { "0": level(), "1": upper } } })
}

fn import() -> Imported {
    let mut ids = SequentialIdGenerator::default();
    convert(&map(), "Village", &mut ids, &OneAssetLibrary).unwrap()
}

#[test]
fn objects_keep_their_placement_layer_and_color() {
    let Imported { scene, .. } = import();
    assert_eq!(scene.name, "Village");
    assert_eq!(scene.size, Point::new(2.0, 1.0));
    // Without the door images (see the wall test).
    let placed: Vec<_> = scene
        .objects
        .iter()
        .filter(|o| o.asset != hash(2) && o.asset != hash(3))
        .collect();
    assert_eq!(placed.len(), 2, "the missing asset is skipped");
    let last = placed[1];
    assert_eq!(last.transform.position, Point::new(2.0, 1.0));
    assert!((last.transform.rotation - 90.0).abs() < 1e-4);
    assert!(last.transform.mirror);
    assert_eq!(last.appearance.mask_color, Color::from_hex("#3a5f2b"));
    assert_eq!(
        scene.layer(last.layer).unwrap().kind,
        LayerKind::Overhead,
        "layer 900 is above roofs"
    );
    assert_eq!(
        placed[0].transform.scale,
        Point::new(2.0, 2.0),
        "drawn by layer"
    );
}

#[test]
fn walls_get_their_doors_and_windows() {
    let Imported { scene, .. } = import();
    let wall = &scene.walls[0];
    assert_eq!(
        wall.points,
        [
            Point::new(0.0, 0.0),
            Point::new(4.0, 0.0),
            Point::new(4.0, 4.0)
        ]
    );
    let door = &scene.doors[0];
    assert_eq!(
        (door.segment, door.span),
        (0, (0.375, 0.625)),
        "1 cell wide, centered at 2"
    );
    assert_eq!((door.kind, door.state), (DoorKind::Door, DoorState::Open));
    assert_eq!(scene.doors[1].kind, DoorKind::Window);
    assert_eq!(scene.doors[1].segment, 1);
    assert_eq!(wall.style, Some(hash(6)), "drawn with its texture");
    assert!(wall.shadow);
    // The portals' textures are the doors' images (ADR-0066), not objects.
    assert_eq!(scene.doors[0].art, Some(hash(2)));
    assert_eq!(scene.doors[1].art, Some(hash(3)));
    assert!(
        !scene
            .objects
            .iter()
            .any(|o| o.asset == hash(2) || o.asset == hash(3)),
        "no separate door objects"
    );
}

#[test]
fn floors_terrain_water_and_lights_come_along() {
    let Imported { scene, .. } = import();
    assert_eq!(scene.fills[0].polygon.len(), 3);
    assert_eq!(scene.fills[0].tint, None, "white means untinted");
    assert_eq!(
        scene.fills[1].polygon,
        [
            Point::new(1.0, 0.0),
            Point::new(2.0, 0.0),
            Point::new(2.0, 2.0)
        ],
        "position, scale and rotation of the pattern node apply"
    );
    let t = scene.terrain.as_ref().unwrap();
    assert_eq!(t.slots[0], Some(hash(5)));
    assert_eq!(
        t.slots[1], None,
        "Dungeondraft's own textures aren't in packs"
    );
    assert_eq!(t.sample(t.index(0, 0)), [255, 0, 0, 0]);
    assert_eq!(t.sample(t.index(1, 0)), [0, 255, 0, 0]);
    assert_eq!(scene.fluids[0].holes.len(), 1, "the island");
    let light = &scene.lights[0];
    assert_eq!((light.bright, light.dim, light.intensity), (1.5, 6.0, 0.5));
    assert_eq!(light.color, Color::rgb(0x11, 0x22, 0x33));
}

#[test]
fn eight_terrain_slots_come_along() {
    let mut eight = map();
    let terrain = &mut eight["world"]["levels"]["0"]["terrain"];
    let count = terrain["splat"].as_str().unwrap().matches(',').count() + 1;
    // The second splat map: slot 7 everywhere.
    let second: Vec<&str> = (0..count)
        .map(|i| if i % 4 == 2 { "255" } else { "0" })
        .collect();
    terrain["splat2"] = json!(format!("PoolByteArray( {} )", second.join(", ")));
    let mut ids = SequentialIdGenerator::default();
    let Imported { scene, .. } = convert(&eight, "Village", &mut ids, &OneAssetLibrary).unwrap();
    let t = scene.terrain.as_ref().unwrap();
    assert_eq!(t.slot_count(), 8);
    assert_eq!(t.sample(t.index(0, 0))[..4], [255, 0, 0, 0]);
    assert_eq!(t.sample(t.index(0, 0))[4..], [0, 0, 255, 0]);
}

#[test]
fn every_level_comes_along_with_its_walls() {
    let Imported { scene, .. } = import();
    let levels = scene.levels();
    let names: Vec<&str> = levels.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, ["Level 1", "Attic"]);
    assert_eq!(levels[1].elevation, 10.0);
    let (ground, attic) = (levels[0].id, levels[1].id);
    assert_eq!(scene.level.id, ground);
    assert_eq!(scene.walls.len(), 2);
    assert_eq!(scene.walls[0].levels, [ground]);
    assert_eq!(scene.walls[1].levels, [attic]);
    assert_eq!(scene.level_walls().count(), 1);
    assert_eq!(scene.lights[0].levels, [ground]);
    assert!(
        scene.other_levels[0].objects.is_empty(),
        "the attic has its own art"
    );
}

#[test]
fn a_single_level_stays_plain() {
    let mut ids = SequentialIdGenerator::default();
    let map = json!({ "world": { "width": 2, "height": 1, "levels": { "0": level() } } });
    let Imported { scene, .. } = convert(&map, "Village", &mut ids, &OneAssetLibrary).unwrap();
    assert_eq!(scene.levels().len(), 1);
    assert_eq!(scene.level, LevelInfo::ground());
    assert!(scene.walls.iter().all(|w| w.levels.is_empty()));
}

#[test]
fn roofs_become_shaded_fills_on_their_layer() {
    let Imported { scene, .. } = import();
    let roofs = scene
        .layers
        .iter()
        .find(|l| l.name == "Roofs")
        .expect("a Roofs layer");
    let fills: Vec<_> = scene.fills.iter().filter(|f| f.layer == roofs.id).collect();
    assert_eq!(fills.len(), 2, "one per side");
    assert!(fills.iter().all(|f| f.texture == hash(7)));
    // The ridge runs along y = 1 from x 0 to 2; each side is half a cell.
    let ys = |f: &Fill| {
        f.polygon
            .iter()
            .map(|p| p.y)
            .fold((f64::MAX, f64::MIN), |(a, b), y| (a.min(y), b.max(y)))
    };
    let mut spans: Vec<(f64, f64)> = fills.iter().map(|f| ys(f)).collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(spans, [(0.5, 1.0), (1.0, 1.5)]);
    // The sun shines down the map (90°): the upper side is in shade.
    let upper = fills.iter().find(|f| ys(f).0 == 0.5).unwrap();
    let lower = fills.iter().find(|f| ys(f).0 == 1.0).unwrap();
    assert!(
        upper.shade > 0.3 && lower.shade == 0.0,
        "{} {}",
        upper.shade,
        lower.shade
    );
    // The tiles' top is at the ridge on both sides.
    assert!((upper.rotation - 180.0).abs() < 1e-9, "{}", upper.rotation);
    assert_eq!(lower.rotation, 0.0);
    // The ridge gets its strip; this roof has no edge texture.
    let [ridge] = scene.paths.as_slice() else {
        panic!("one strip: {:?}", scene.paths);
    };
    assert_eq!((ridge.layer, &ridge.texture), (Some(roofs.id), &hash(8)));
    assert_eq!(ridge.points, [Point::new(0.0, 1.0), Point::new(2.0, 1.0)]);
    assert_eq!(ridge.width, 1.0, "as wide as the texture is high");
    // Roofs lie above every object layer, GM on top.
    let at = |name: &str| scene.layers.iter().position(|l| l.name == name);
    assert_eq!(scene.layers.last().unwrap().kind, LayerKind::Gm);
    assert!(at("Roofs") > at("Layer 100"));
}

#[test]
fn a_bent_roof_turns_its_tiles_at_the_corner() {
    let mut map = map();
    let roof = &mut map["world"]["levels"]["0"]["roofs"]["roofs"][0];
    roof["points"] = json!("PoolVector2Array( 0, 0, 1024, 0, 1024, 1024 )");
    roof["type"] = json!(1);
    let mut ids = SequentialIdGenerator::default();
    let Imported { scene, warnings } = convert(&map, "Bent", &mut ids, &OneAssetLibrary).unwrap();
    let mut turns: Vec<f64> = scene
        .fills
        .iter()
        .filter(|f| f.texture == hash(7))
        .map(|f| f.rotation.round())
        .collect();
    turns.sort_by(f64::total_cmp);
    assert_eq!(turns, [0.0, 90.0, 180.0, 270.0], "each side of each part");
    let text = warnings.join("\n");
    assert!(text.contains("1 hip roof"), "{text}");
}

#[test]
fn what_isnt_imported_is_reported() {
    let Imported { warnings, .. } = import();
    let text = warnings.join("\n");
    assert!(!text.contains("roofs"), "roofs come along: {text}");
    assert!(text.contains("assets aren't in your library"), "{text}");
    assert!(!text.contains("cave"), "an empty cave isn't mentioned");
    assert!(
        text.contains("1 of Dungeondraft's built-in assets"),
        "{text}"
    );
}

#[test]
fn files_that_are_no_maps_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("x.dungeondraft_map");
    std::fs::write(&path, "{}").unwrap();
    let mut ids = SequentialIdGenerator::default();
    assert!(matches!(
        DungeondraftImporter.import(&path, &mut ids, &OneAssetLibrary),
        Err(ImportError::Invalid(_))
    ));
}

#[test]
fn upper_levels_without_their_own_painted_terrain_get_none() {
    let mut copied = map();
    let levels = copied["world"]["levels"].as_object_mut().unwrap();
    let ground = levels["0"].clone();
    levels.insert("1".into(), ground.clone());
    levels["0"]["label"] = json!("Ground");
    levels["1"]["label"] = json!("Roofs");
    let mut ids = SequentialIdGenerator::default();
    let Imported { scene, .. } = convert(&copied, "Village", &mut ids, &OneAssetLibrary).unwrap();
    assert!(scene.terrain.is_some(), "the ground keeps it");
    let roofs = scene
        .other_levels
        .iter()
        .find(|l| l.info.name == "Roofs")
        .unwrap();
    assert!(roofs.terrain.is_none(), "the copy upstairs is dropped");

    // Unpainted terrain (Dungeondraft's default on a new level) too.
    let mut fresh = map();
    let levels = fresh["world"]["levels"].as_object_mut().unwrap();
    let mut upper = levels["0"].clone();
    upper["label"] = json!("Upstairs");
    upper["terrain"]["splat"] = json!(format!(
        "PoolByteArray( {} )",
        ["255, 0, 0, 0"; 8].join(", ")
    ));
    levels.insert("1".into(), upper);
    levels["0"]["label"] = json!("Ground");
    let Imported { scene, .. } = convert(&fresh, "Village", &mut ids, &OneAssetLibrary).unwrap();
    let upstairs = scene
        .other_levels
        .iter()
        .find(|l| l.info.name == "Upstairs")
        .unwrap();
    assert!(
        upstairs.terrain.is_none(),
        "unpainted terrain upstairs is no floor"
    );
}

#[test]
fn levels_get_heights_from_their_names() {
    let labels = |names: &[&str]| -> Vec<String> { names.iter().map(|n| n.to_string()).collect() };
    assert_eq!(
        elevations(&labels(&["Underground", "Roofs", "Ground"])),
        [-10.0, 10.0, 0.0]
    );
    assert_eq!(
        elevations(&labels(&["Cellar", "House", "Attic"])),
        [-10.0, 0.0, 10.0],
        "without a ground name: the first level not below ground"
    );
    assert_eq!(elevations(&labels(&["Level 1", "Level 2"])), [0.0, 10.0]);
}

#[test]
fn a_map_too_large_for_memory_is_refused() {
    for (width, height) in [(1e9, 1.0), (2.0, 0.0), (-3.0, 4.0)] {
        let mut huge = map();
        huge["world"]["width"] = json!(width);
        huge["world"]["height"] = json!(height);
        let mut ids = SequentialIdGenerator::default();
        let result = convert(&huge, "Huge", &mut ids, &OneAssetLibrary);
        assert!(
            matches!(&result, Err(ImportError::Invalid(e)) if e.contains("1 to 1000")),
            "{width} × {height}"
        );
    }
}
