use std::io::Read;

use mapsloth_application::ports::{AssetError, AssetImages, DecodedImage, NoAssets};
use mapsloth_domain::{
    geometry::{Point, Rect},
    id::{AnchorId, PortalId, SceneId},
    opaque::Opaque,
    portal::{Anchor, Portal, Trigger},
    scene::{ContentHash, Grid, Scene},
};
use mapsloth_plugin_api::{MapSource, PackageJob};
use tempfile::TempDir;
use zip::ZipArchive;

use super::*;

struct NoImages;

impl AssetImages for NoImages {
    fn decode(&self, _: &ContentHash, _: u32) -> Result<DecodedImage, AssetError> {
        unreachable!("the maps have no assets")
    }
}

fn map(id: u128, name: &str) -> Scene {
    let size = Point::new(2.0, 2.0);
    Scene::new(SceneId(id), name, Grid::default(), size, vec![])
}

/// A portal of the area `anchor` to `target`.
fn portal(anchor: u128, target: Target) -> Portal {
    let rect = Rect {
        min: Point::new(0.0, 0.0),
        max: Point::new(1.0, 1.0),
    };
    let anchor = Anchor {
        id: AnchorId(anchor),
        rect,
        facing: 0.0,
        level: None,
        art: None,
    };
    Portal {
        id: PortalId(anchor.id.0),
        label: "Stairs".into(),
        anchor,
        target,
        bidirectional: true,
        trigger: Trigger::Enter,
        elevation_change: 0.0,
        active: true,
        levels: Vec::new(),
        opaque: Opaque::default(),
    }
}

fn into_map(scene: u128, anchor: u128) -> Target {
    Target::Elsewhere {
        scene: SceneId(scene),
        anchor: AnchorId(anchor),
        file: None,
        label: "there".into(),
    }
}

/// Packages `maps` (their categories, the map) as “The Würm War”.
fn packaged(maps: Vec<(&[&str], Scene)>) -> (TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("war.zip");
    let job = PackageJob {
        packager: &FoundryMapPackager::default(),
        assets: &NoAssets,
        images: &NoImages,
        pixels_per_cell: 10,
    };
    let about = PackageInfo {
        id: 7,
        name: "The Würm War".into(),
    };
    let maps = maps
        .into_iter()
        .map(|(categories, scene)| MapSource {
            categories: categories.iter().map(ToString::to_string).collect(),
            name: scene.name.clone(),
            load: Box::new(move || Ok(scene)),
        })
        .collect();
    job.run(&about, &path, maps, &mut |_, _| Ok(())).unwrap();
    (dir, path)
}

fn read(path: &Path, name: &str) -> Vec<u8> {
    let mut zip = ZipArchive::new(File::open(path).unwrap()).unwrap();
    let mut bytes = Vec::new();
    zip.by_name(name).unwrap().read_to_end(&mut bytes).unwrap();
    bytes
}

/// The adventure in the module's compendium.
fn adventure(path: &Path) -> Value {
    let log = read(path, "mapsloth-the-wuerm-war/packs/maps/000003.log");
    // Its pieces without their headers.
    let record: Vec<u8> = log
        .chunks(32 * 1024)
        .flat_map(|b| &b[7..])
        .copied()
        .collect();
    let start = record.iter().position(|b| *b == b'{').unwrap();
    serde_json::from_slice(&record[start..]).unwrap()
}

#[test]
fn a_collection_becomes_a_module_with_an_adventure() {
    let (dir, path) = packaged(vec![
        (&[], map(1, "Gate")),
        (&["City", "Sewers"], map(2, "Gate")),
    ]);
    let manifest: Value =
        serde_json::from_slice(&read(&path, "mapsloth-the-wuerm-war/module.json")).unwrap();
    assert_eq!(manifest["id"], "mapsloth-the-wuerm-war");
    assert_eq!(manifest["title"], "The Würm War");
    assert_eq!(manifest["packs"][0]["type"], "Adventure");
    let doc = adventure(&path);
    let folders = doc["folders"].as_array().unwrap();
    let names: Vec<_> = folders
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["The Würm War", "City", "Sewers"]);
    assert_eq!(folders[0]["folder"], Value::Null);
    assert_eq!(folders[1]["folder"], folders[0]["_id"]);
    assert_eq!(folders[2]["folder"], folders[1]["_id"]);
    let scenes = doc["scenes"].as_array().unwrap();
    assert_eq!(scenes[0]["folder"], folders[0]["_id"]);
    assert_eq!(scenes[1]["folder"], folders[2]["_id"]);
    // Maps of one name keep their images apart, and every image named is there.
    for (scene, name) in scenes.iter().zip(["gate", "gate-2"]) {
        let src = scene["levels"][0]["background"]["src"].as_str().unwrap();
        let own = format!("scenes/{name}/{name}.png");
        let start = format!("modules/mapsloth-the-wuerm-war/{own}?v=");
        assert!(src.starts_with(&start), "{src}");
        read(&path, &format!("mapsloth-the-wuerm-war/{own}"));
        let thumb = scene["thumb"].as_str().unwrap();
        read(&path, thumb.trim_start_matches("modules/"));
    }
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1, "no leftovers");
}

#[test]
fn portals_between_the_maps_move_tokens() {
    let mut gate = map(1, "Gate");
    gate.portals = vec![portal(10, into_map(2, 20)), portal(11, into_map(3, 30))];
    let mut cellar = map(2, "Cellar");
    cellar.portals = vec![portal(20, into_map(1, 10))];
    let (_dir, path) = packaged(vec![(&[], gate), (&[], cellar)]);
    let doc = adventure(&path);
    let behavior = |scene: usize, region: usize| {
        doc["scenes"][scene]["regions"][region]["behaviors"][0]["system"]["destinations"][0].clone()
    };
    let region =
        |scene, anchor| json!(format!("Scene.{}.Region.{}", doc_id(scene), doc_id(anchor)));
    assert_eq!(behavior(0, 0), region(2, 20));
    assert_eq!(behavior(1, 0), region(1, 10));
    assert_eq!(behavior(0, 1), Value::Null, "that map isn't in the package");
}

#[test]
fn a_copied_map_gets_an_id_of_its_own_and_deep_categories_end_in_the_last_folder() {
    let (_dir, path) = packaged(vec![
        (&["a", "b", "c", "d"], map(1, "Gate")),
        (&[], map(1, "Copy")),
    ]);
    let doc = adventure(&path);
    assert_ne!(doc["scenes"][0]["_id"], doc["scenes"][1]["_id"]);
    let folders = doc["folders"].as_array().unwrap();
    assert_eq!(folders.len(), 4);
    assert_eq!(doc["scenes"][0]["folder"], folders[3]["_id"]);
}

#[test]
fn a_failed_package_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("war.zip");
    let about = PackageInfo {
        id: 7,
        name: "War".into(),
    };
    let package = FoundryMapPackager::default().start(&about, &path).unwrap();
    drop(package);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}
