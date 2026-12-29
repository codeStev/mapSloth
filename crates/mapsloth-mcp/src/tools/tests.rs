//! Tests of the MCP tools against a fake host.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Mutex, mpsc},
    thread,
};

use mapsloth_application::{
    bake::{LevelBake, SeparateArt},
    document::{Document, new_scene, new_scene_of},
    ports::{
        AssetError, AssetFacets, AssetImages, AssetLibrary, AssetLocation, AssetLookup,
        AssetSummary, DecodedImage, IdGenerator, ImportReport, NoAssets, PackInfo, RepositoryError,
        SceneRepository, SequentialIdGenerator, StoredMap, TagSet,
    },
    print::{
        bake::PageImages,
        model::{Item, Page},
    },
    progress::Progress,
    progress::Steps as ProgressSteps,
    testing::MemoryPrefabStore,
};
use mapsloth_plugin_api::{
    Connection, DocumentError, ExportError, Exporter, HostJob, LinkError, PrintWriter, Sent,
    VttLink, VttScene, VttStructure, World,
};

use serde::de::DeserializeOwned;

use super::*;

fn hash() -> ContentHash {
    ContentHash::parse(&format!("sha256-{}", "a".repeat(64))).unwrap()
}

/// One asset, "Barrel".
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
        Ok(self.asset(&hash())?.into_iter().collect())
    }
    fn count(&self, _: &AssetQuery) -> Result<usize, AssetError> {
        Ok(1)
    }
    fn facets(&self, _: &AssetQuery) -> Result<AssetFacets, AssetError> {
        let count = |value: &str, n| FacetCount {
            value: value.into(),
            label: value.into(),
            count: n,
        };
        Ok(AssetFacets {
            categories: vec![count("objects", 1)],
            tag_sets: vec![TagSet {
                name: "Furniture".into(),
                count: 1,
                tags: vec![count("Barrels", 1), count("Tables", 0)],
            }],
            ..AssetFacets::default()
        })
    }
    fn asset(&self, h: &ContentHash) -> Result<Option<AssetSummary>, AssetError> {
        Ok(Some(AssetSummary {
            hash: h.clone(),
            name: "Barrel".into(),
            category: "objects".into(),
            pack: "test".into(),
            width: 256,
            height: 256,
            colorable: false,
            wall_mounted: false,
            tintable: false,
        }))
    }
    fn find(&self, _: &str, _: &str) -> Result<Option<ContentHash>, AssetError> {
        Ok(None)
    }
    fn read(&self, _: &ContentHash) -> Result<Vec<u8>, AssetError> {
        unimplemented!()
    }
    fn locations(&self, h: &ContentHash) -> Result<Vec<AssetLocation>, AssetError> {
        Ok(if *h == hash() {
            vec![AssetLocation {
                pack: "test".into(),
                pack_name: "Test Pack".into(),
                file: PathBuf::from("/packs/test.dungeondraft_pack"),
                inside: Some("textures/objects/Barrel.png".into()),
            }]
        } else {
            Vec::new()
        })
    }
}

/// A wall-mounted asset (1 × 0.5 cells); everything else is a placeholder.
fn sconce() -> ContentHash {
    ContentHash::parse(&format!("sha256-{}", "b".repeat(64))).unwrap()
}

struct Lookup;

impl AssetLookup for Lookup {
    fn base_size(&self, hash: &ContentHash) -> Point {
        if *hash == sconce() {
            Point::new(1.0, 0.5)
        } else {
            NoAssets.base_size(hash)
        }
    }
    fn texture(&self, _: &ContentHash) -> Option<Arc<DecodedImage>> {
        None
    }
    /// Only the sconce has a colour mask.
    fn colorable(&self, hash: &ContentHash) -> bool {
        *hash == sconce()
    }
    fn wall_mounted(&self, hash: &ContentHash) -> bool {
        *hash == sconce()
    }
}

/// Every asset is a grey square.
pub(crate) struct Grey;

impl AssetImages for Grey {
    fn decode(&self, _: &ContentHash, _: u32) -> Result<DecodedImage, AssetError> {
        Ok(DecodedImage {
            width: 4,
            height: 4,
            rgba: vec![128; 64],
        })
    }
}

/// Tools on a new map owned by a stand-in for the app's main thread.
fn tools() -> MapSlothMcp {
    MapSlothMcp::new(fake_host(), Arc::new(test_ports()))
}

/// Grey images, prefabs in memory, one exporter writing `.txt` files.
pub(crate) fn test_ports() -> Ports {
    Ports {
        images: Arc::new(Grey),
        prefabs: Box::new(MemoryPrefabStore::default()),
        exporters: vec![Arc::new(TextExporter)],
        printer: Arc::new(PageCounter),
        maps: Arc::new(MemorySceneRepository::default()),
    }
}

/// Bakes every map part and writes how many pages there were.
struct PageCounter;

impl PrintWriter for PageCounter {
    fn name(&self) -> &str {
        "PDF"
    }
    fn extension(&self) -> &str {
        "pdf"
    }
    fn write(
        &self,
        pages: &[Page],
        images: &dyn PageImages,
        path: &Path,
        _: &mut Progress<'_>,
    ) -> Result<(), ExportError> {
        for item in pages.iter().flat_map(|p| &p.items) {
            if let Item::Map(part) = item {
                images.image(part).unwrap();
            }
        }
        std::fs::write(path, pages.len().to_string()).unwrap();
        Ok(())
    }
}

/// Scenes in memory; saving also leaves an empty file, so checks for
/// existing files see it.
#[derive(Default)]
struct MemorySceneRepository(Mutex<HashMap<PathBuf, Scene>>);

impl SceneRepository for MemorySceneRepository {
    fn list(&self, _: &Path) -> Result<Vec<StoredMap>, RepositoryError> {
        Ok(Vec::new())
    }
    fn load(&self, path: &Path) -> Result<Scene, RepositoryError> {
        self.0
            .lock()
            .unwrap()
            .get(path)
            .cloned()
            .ok_or(RepositoryError::NotFound)
    }
    fn save(&self, scene: &Scene, path: &Path) -> Result<(), RepositoryError> {
        std::fs::write(path, b"").map_err(|e| RepositoryError::Io(e.to_string()))?;
        self.0
            .lock()
            .unwrap()
            .insert(path.to_path_buf(), scene.clone());
        Ok(())
    }
}

/// Writes how many levels it got.
struct TextExporter;

impl Exporter for TextExporter {
    fn name(&self) -> &str {
        "Text"
    }
    fn extension(&self) -> &str {
        "txt"
    }
    /// The level count, and an image next to it (like a VTT export's
    /// background).
    fn export(&self, _: &Scene, levels: &[LevelBake], path: &Path) -> Result<(), ExportError> {
        std::fs::write(path, levels.len().to_string())
            .and_then(|()| std::fs::write(path.with_extension("png"), "image"))
            .map_err(|e| ExportError::Io(e.to_string()))
    }
    fn files(&self, _: &Scene, path: &Path) -> Vec<PathBuf> {
        vec![path.to_path_buf(), path.with_extension("png")]
    }
    /// The map beside it, like a Foundry export (ADR-0096).
    fn map_copy(&self, path: &Path) -> Option<PathBuf> {
        Some(path.with_extension("slothmap"))
    }
}

/// The file actions of the stand-in app.
struct Files<'a> {
    document: &'a mut Document,
    repository: &'a MemorySceneRepository,
    ids: &'a mut SequentialIdGenerator,
    target: Option<VttTarget>,
}

impl Documents for Files<'_> {
    fn state(&self) -> DocumentState {
        DocumentState {
            path: self.document.path().map(Path::to_path_buf),
            title: self.document.title(),
            dirty: self.document.is_dirty(),
        }
    }
    fn save(&mut self, path: Option<&Path>) -> Result<PathBuf, DocumentError> {
        match path {
            Some(p) => {
                self.document
                    .save_as(self.repository, p)
                    .map_err(|error| DocumentError::File {
                        path: p.to_path_buf(),
                        error,
                    })?
            }
            None => self
                .document
                .save(self.repository)
                .map_err(|_| DocumentError::NoPath)?,
        }
        Ok(self.document.path().unwrap().to_path_buf())
    }
    fn open(&mut self, path: &Path) -> Result<String, DocumentError> {
        *self.document =
            Document::open(self.repository, path).map_err(|error| DocumentError::File {
                path: path.to_path_buf(),
                error,
            })?;
        Ok("opened".into())
    }
    fn new_map(&mut self, size: Point) {
        *self.document = Document::new(new_scene_of(self.ids, size));
    }
    fn vtt_target(&self) -> Option<VttTarget> {
        self.target.clone()
    }
}

/// A host for a new map owned by a stand-in for the app's main thread.
pub(crate) fn fake_host() -> Host {
    fake_host_sending_to(None)
}

/// A fake host whose user picked `target` to send maps to.
fn fake_host_sending_to(target: Option<VttTarget>) -> Host {
    let (tx, rx) = mpsc::channel::<HostJob>();
    thread::spawn(move || {
        let mut ids = SequentialIdGenerator::default();
        let mut document = Document::new(new_scene(&mut ids));
        let repository = MemorySceneRepository::default();
        let mut selection = Selection::default();
        let mut status = String::new();
        for job in rx {
            match job {
                HostJob::Map(job) => {
                    let target_layer = document.object_layer().ok();
                    let mut cx = HostContext {
                        editor: document.editor_mut(),
                        selection: &mut selection,
                        ids: &mut ids,
                        library: &OneAssetLibrary,
                        assets: &Lookup,
                        images: &Grey,
                        target_layer,
                        color: None,
                        status: &mut status,
                    };
                    job(&mut cx);
                }
                HostJob::Document(job) => job(&mut Files {
                    document: &mut document,
                    repository: &repository,
                    ids: &mut ids,
                    target: target.clone(),
                }),
            }
        }
    });
    Host::new(move |job| tx.send(job).is_ok())
}

fn json_of(result: &CallToolResult) -> Value {
    assert_ne!(result.is_error, Some(true), "{result:?}");
    let text = &result.content[0].as_text().expect("text").text;
    serde_json::from_str(text).unwrap()
}

#[test]
fn every_tool_is_registered() {
    let mut names: Vec<String> = MapSlothMcp::tool_router()
        .list_all()
        .into_iter()
        .map(|t| t.name.to_string())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "add_door",
            "add_fill",
            "add_layer",
            "add_level",
            "add_light",
            "add_note",
            "add_portal",
            "arrange_objects",
            "asset_location",
            "asset_overview",
            "break_object",
            "check_walls",
            "delete_elements",
            "delete_objects",
            "delete_prefab",
            "draw_path",
            "draw_wall",
            "duplicate_objects",
            "edit_door",
            "edit_fill",
            "edit_layer",
            "edit_level",
            "edit_light",
            "edit_note",
            "edit_path",
            "edit_portal",
            "edit_prefab",
            "edit_wall",
            "export_map",
            "get_map",
            "link_portal",
            "list_elements",
            "list_objects",
            "list_prefabs",
            "move_paint",
            "move_to_layer",
            "move_to_level",
            "new_map",
            "open_map",
            "paint_liquid",
            "paint_terrain",
            "place_object",
            "place_objects",
            "preview_assets",
            "print_map",
            "recolor_objects",
            "redo",
            "remove_paint",
            "save_map",
            "save_prefab",
            "scale_lights",
            "scatter_objects",
            "screenshot",
            "search_assets",
            "select_element",
            "select_objects",
            "send_map",
            "set_layer",
            "set_map",
            "set_terrain_slot",
            "stamp_prefab",
            "switch_level",
            "transform_objects",
            "undo",
        ]
    );
}

#[tokio::test]
async fn objects_are_placed_moved_and_undone() {
    let t = tools();
    let found = json_of(
        &t.search_assets(Parameters(SearchAssets {
            query: "barrel".into(),
            category: None,
            pack: None,
            tags: None,
            offset: None,
            limit: None,
        }))
        .await,
    );
    let asset = found[0]["hash"].as_str().unwrap().to_string();
    let placed = json_of(
        &t.place_object(Parameters(PlaceObject {
            asset,
            x: 3.5,
            y: 4.5,
            rotation: Some(90.0),
            scale: None,
            color: None,
            layer: None,
            on_wall: None,
        }))
        .await,
    );
    let id = placed["id"].as_str().unwrap().to_string();
    json_of(
        &t.transform_objects(Parameters(TransformObjects {
            ids: vec![id.clone()],
            dx: Some(2.0),
            dy: None,
            rotation: None,
            scale: Some(2.0),
        }))
        .await,
    );
    let listed = json_of(
        &t.list_objects(Parameters(ListObjects {
            offset: None,
            limit: None,
        }))
        .await,
    );
    assert_eq!(listed["objects"][0]["id"], id.as_str());
    assert_eq!(listed["objects"][0]["x"], 5.5);
    assert_eq!(listed["objects"][0]["rotation"], 90.0);
    assert_eq!(listed["objects"][0]["name"], "Barrel");
    let undone = json_of(&t.undo(Parameters(Steps { steps: Some(2) })).await);
    assert_eq!(undone["undone"].as_array().unwrap().len(), 2);
    let map = json_of(&t.get_map().await);
    assert_eq!(map["current_level"]["objects"], 0);
}

#[tokio::test]
async fn many_objects_are_placed_in_one_undo_step_or_none_at_all() {
    let t = tools();
    let at = |x: f64, asset: String| PlaceObject {
        asset,
        x,
        y: 2.5,
        rotation: None,
        scale: None,
        color: None,
        layer: None,
        on_wall: None,
    };
    let barrel = hash().as_str().to_string();
    let refused = t
        .place_objects(Parameters(PlaceObjects {
            objects: vec![at(1.5, barrel.clone()), at(2.5, "not-a-hash".into())],
        }))
        .await;
    assert_eq!(refused.is_error, Some(true));
    let message = &refused.content[0].as_text().unwrap().text;
    assert!(message.contains("objects[1]"), "{message}");
    let map = json_of(&t.get_map().await);
    assert_eq!(map["current_level"]["objects"], 0);

    let placed = json_of(
        &t.place_objects(Parameters(PlaceObjects {
            objects: vec![at(1.5, barrel.clone()), at(4.5, barrel)],
        }))
        .await,
    );
    let placed = placed["placed"].as_array().unwrap();
    assert_eq!(placed.len(), 2);
    assert_eq!(placed[1]["x"], 4.5);
    let map = json_of(&t.get_map().await);
    assert_eq!(map["current_level"]["objects"], 2);
    json_of(&t.undo(Parameters(Steps { steps: Some(1) })).await);
    let map = json_of(&t.get_map().await);
    assert_eq!(map["current_level"]["objects"], 0);
}

#[tokio::test]
async fn a_room_gets_a_door_and_a_light() {
    let t = tools();
    json_of(
        &t.draw_wall(Parameters(DrawWall {
            points: vec![[2.0, 2.0], [8.0, 2.0], [8.0, 6.0], [2.0, 6.0]],
            closed: Some(true),
            blocks: None,
            texture: None,
            thickness: None,
            shadow: None,
        }))
        .await,
    );
    json_of(
        &t.add_door(Parameters(AddDoor {
            x: 5.0,
            y: 2.0,
            kind: Some("window".into()),
            width: None,
            sound: None,
        }))
        .await,
    );
    json_of(
        &t.add_light(Parameters(AddLight {
            x: 5.0,
            y: 4.0,
            bright: Some(2.0),
            dim: Some(5.0),
            color: Some("#ffaa00".into()),
            angle: None,
            rotation: None,
            animation: None,
            animation_speed: None,
            animation_intensity: None,
        }))
        .await,
    );
    let doors = json_of(
        &t.list_elements(Parameters(ListElements {
            kind: "doors".into(),
        }))
        .await,
    );
    assert_eq!(doors[0]["kind"], "window");
    let lights = json_of(
        &t.list_elements(Parameters(ListElements {
            kind: "lights".into(),
        }))
        .await,
    );
    assert_eq!(
        (lights[0]["bright"].as_f64(), lights[0]["dim"].as_f64()),
        (Some(2.0), Some(5.0))
    );
    assert_eq!(lights[0]["color"], "#ffaa00");
    let missed = t
        .add_door(Parameters(AddDoor {
            x: 15.0,
            y: 15.0,
            kind: None,
            width: None,
            sound: None,
        }))
        .await;
    assert_eq!(missed.is_error, Some(true), "no wall there");
}

fn listed(t: &MapSlothMcp, kind: &str) -> impl Future<Output = Value> {
    let t = t.clone();
    let kind = kind.to_string();
    async move { json_of(&t.list_elements(Parameters(ListElements { kind })).await) }
}

#[tokio::test]
async fn stairs_lead_to_the_upper_level() {
    let t = tools();
    json_of(
        &t.add_level(Parameters(AddLevel {
            name: "Upstairs".into(),
            below: None,
            switch_to: Some(false),
        }))
        .await,
    );
    let map = json_of(&t.get_map().await);
    assert_eq!(map["levels"].as_array().unwrap().len(), 2);
    assert_eq!(map["levels"][0]["current"], true, "still on the ground");
    let portal = json_of(
        &t.add_portal(Parameters(AddPortal {
            entrance: [4.0, 4.0, 1.0, 1.0],
            target: Some([4.0, 4.0, 1.0, 1.0]),
            target_level: Some("upstairs".into()),
            label: Some("Stairs".into()),
            trigger: Some("interact".into()),
        }))
        .await,
    );
    let portals = listed(&t, "portal").await;
    assert_eq!(portals[0]["id"], portal["id"], "one or many, both will do");
    assert_eq!(portals[0]["label"], "Stairs");
    assert_eq!(portals[0]["trigger"], "interact");
    assert_eq!(portals[0]["target"]["level"], "Upstairs");
    assert_eq!(portals[0]["entrance"], json!([4.0, 4.0, 1.0, 1.0]));
    // One undo step takes the whole portal back.
    json_of(&t.undo(Parameters(Steps { steps: None })).await);
    assert_eq!(listed(&t, "portals").await, json!([]));
    json_of(
        &t.switch_level(Parameters(SwitchLevel {
            name: "Upstairs".into(),
        }))
        .await,
    );
    let map = json_of(&t.get_map().await);
    assert_eq!(map["levels"][1]["current"], true);
    let missing = t
        .switch_level(Parameters(SwitchLevel {
            name: "Cellar".into(),
        }))
        .await;
    assert_eq!(missing.is_error, Some(true));
}

#[tokio::test]
async fn a_cellar_gets_its_height_and_terrain_goes() {
    let t = tools();
    json_of(
        &t.paint_terrain(Parameters(PaintTerrain {
            slot: 1,
            points: vec![[3.0, 3.0]],
            radius: None,
            strength: None,
            hardness: None,
            erase: None,
            layer: None,
            above: None,
        }))
        .await,
    );
    json_of(
        &t.add_level(Parameters(AddLevel {
            name: "Cellar".into(),
            below: Some(true),
            switch_to: Some(false),
        }))
        .await,
    );
    let edited = json_of(
        &t.edit_level(Parameters(EditLevel {
            name: "Cellar".into(),
            new_name: None,
            elevation: Some(-12.0),
            height: Some(12.0),
            remove_terrain: None,
            remove_liquids: None,
            remove: None,
        }))
        .await,
    );
    assert_eq!(edited["elevation"], -12.0);
    let map = json_of(&t.get_map().await);
    assert_eq!(map["levels"][0]["name"], "Cellar", "bottom first");
    assert_eq!(map["levels"][0]["elevation"], -12.0);
    assert_eq!(map["levels"][1]["current"], true, "still on the ground");
    assert!(map["current_level"]["terrain_slots"].is_array());
    let removed = json_of(
        &t.edit_level(Parameters(EditLevel {
            name: "Ground floor".into(),
            new_name: None,
            elevation: None,
            height: None,
            remove_terrain: Some(true),
            remove_liquids: None,
            remove: None,
        }))
        .await,
    );
    assert_eq!(removed["terrain_removed"], true);
    let map = json_of(&t.get_map().await);
    assert!(map["current_level"]["terrain_slots"].is_null());
}

#[tokio::test]
async fn an_object_breaks_into_pieces_and_undo_mends_it() {
    let t = tools();
    let placed = json_of(
        &t.place_object(Parameters(PlaceObject {
            asset: hash().as_str().into(),
            x: 3.0,
            y: 3.0,
            rotation: None,
            scale: Some(2.0),
            color: None,
            layer: None,
            on_wall: None,
        }))
        .await,
    );
    let id = placed["id"].as_str().unwrap().to_string();
    let broken = json_of(
        &t.break_object(Parameters(BreakObject {
            id: id.clone(),
            impacts: None,
            line: Some(vec![[2.0, 2.2], [4.0, 3.8]]),
            pieces: Some(4),
            roughness: None,
            seed: None,
        }))
        .await,
    );
    let pieces = broken["pieces"].as_array().unwrap().len();
    assert!(pieces >= 2, "{broken}");
    let list = || async {
        json_of(
            &t.list_objects(Parameters(ListObjects {
                offset: None,
                limit: None,
            }))
            .await,
        )
    };
    let objects = list().await;
    assert_eq!(objects["total"], pieces);
    assert_eq!(objects["objects"][0]["piece"], true);
    let missed = t
        .break_object(Parameters(BreakObject {
            id: objects["objects"][0]["id"].as_str().unwrap().into(),
            impacts: Some(vec![[30.0, 30.0]]),
            line: None,
            pieces: None,
            roughness: None,
            seed: None,
        }))
        .await;
    assert_eq!(missed.is_error, Some(true), "an impact off the piece");
    json_of(&t.undo(Parameters(Steps { steps: None })).await);
    let mended = list().await;
    assert_eq!(mended["total"], 1);
    assert_eq!(mended["objects"][0]["id"], id.as_str());
}

#[tokio::test]
async fn objects_move_to_another_level() {
    let t = tools();
    json_of(
        &t.add_level(Parameters(AddLevel {
            name: "Upstairs".into(),
            below: None,
            switch_to: Some(false),
        }))
        .await,
    );
    let placed = json_of(
        &t.place_object(Parameters(PlaceObject {
            asset: hash().as_str().into(),
            x: 1.0,
            y: 1.0,
            rotation: None,
            scale: None,
            color: None,
            layer: None,
            on_wall: None,
        }))
        .await,
    );
    let moved = json_of(
        &t.move_to_level(Parameters(MoveToLevel {
            level: "upstairs".into(),
            objects: Some(vec![placed["id"].as_str().unwrap().into()]),
            fills: None,
            paths: None,
            walls: None,
            lights: None,
        }))
        .await,
    );
    assert_eq!(moved["moved"], 1);
    let list = || async {
        json_of(
            &t.list_objects(Parameters(ListObjects {
                offset: None,
                limit: None,
            }))
            .await,
        )
    };
    assert_eq!(list().await["objects"], json!([]), "gone from the ground");
    json_of(
        &t.switch_level(Parameters(SwitchLevel {
            name: "Upstairs".into(),
        }))
        .await,
    );
    assert_eq!(list().await["objects"][0]["id"], placed["id"]);
}

#[tokio::test]
async fn ground_is_filled_pathed_painted_and_flooded() {
    let t = tools();
    let texture = hash().as_str().to_string();
    let fill = json_of(
        &t.add_fill(Parameters(AddFill {
            rotation: None,
            texture: texture.clone(),
            polygon: None,
            rect: Some([1.0, 1.0, 4.0, 3.0]),
            scale: None,
            color: None,
            layer: None,
        }))
        .await,
    );
    let fills = listed(&t, "fills").await;
    assert_eq!(fills[0]["id"], fill["id"]);
    assert_eq!(fills[0]["polygon"].as_array().unwrap().len(), 4);
    json_of(
        &t.draw_path(Parameters(DrawPath {
            layer: None,
            texture: texture.clone(),
            points: vec![[0.0, 5.0], [10.0, 5.0]],
            width: None,
        }))
        .await,
    );
    assert_eq!(listed(&t, "paths").await[0]["width"], 1.5);
    let path = listed(&t, "paths").await[0].clone();
    assert_eq!(path["layer"], "ground");
    let onto = |layer: &str| EditPath {
        id: path["id"].as_str().unwrap().into(),
        layer: Some(layer.into()),
        points: None,
        width: None,
        texture: None,
        smooth: None,
        fade: None,
        closed: None,
    };
    json_of(&t.edit_path(Parameters(onto("objects"))).await);
    assert_eq!(listed(&t, "paths").await[0]["layer"], "Objects");
    let missing = t.edit_path(Parameters(onto("Attic"))).await;
    assert_eq!(missing.is_error, Some(true));
    json_of(&t.edit_path(Parameters(onto("Ground"))).await);
    assert_eq!(listed(&t, "paths").await[0]["layer"], "ground");
    json_of(
        &t.set_terrain_slot(Parameters(SetTerrainSlot {
            slot: 2,
            texture: Some(texture),
            color: None,
            remove: None,
            layer: None,
            above: None,
        }))
        .await,
    );
    json_of(
        &t.paint_terrain(Parameters(PaintTerrain {
            slot: 2,
            points: vec![[3.0, 3.0], [8.0, 3.0]],
            radius: None,
            strength: Some(1.0),
            hardness: None,
            erase: None,
            layer: None,
            above: None,
        }))
        .await,
    );
    json_of(
        &t.paint_liquid(Parameters(PaintLiquid {
            layer: None,
            kind: Some("lava".into()),
            points: vec![[10.0, 10.0], [14.0, 10.0]],
            radius: Some(2.0),
            erase: None,
        }))
        .await,
    );
    let map = json_of(&t.get_map().await);
    assert!(map["current_level"]["terrain_slots"][1].is_string());
    assert_eq!(map["current_level"]["liquid_areas"], 1);
    // Erasing without a kind takes the lava; remove_liquids clears it.
    json_of(
        &t.paint_liquid(Parameters(PaintLiquid {
            layer: None,
            kind: None,
            points: vec![[9.0, 10.0], [15.0, 10.0]],
            radius: Some(3.0),
            erase: Some(true),
        }))
        .await,
    );
    let map = json_of(&t.get_map().await);
    assert_eq!(map["current_level"]["liquid_areas"], 0, "erased");
    json_of(&t.undo(Parameters(Steps { steps: None })).await);
    let removed = json_of(
        &t.edit_level(Parameters(EditLevel {
            name: "Ground floor".into(),
            new_name: None,
            elevation: None,
            height: None,
            remove_terrain: None,
            remove_liquids: Some(true),
            remove: None,
        }))
        .await,
    );
    assert_eq!(removed["liquids_removed"], true);
    json_of(&t.undo(Parameters(Steps { steps: None })).await);
    let map = json_of(&t.get_map().await);
    assert_eq!(map["current_level"]["liquid_areas"], 1, "both undone");
    // Each stroke is one undo step.
    let undone = json_of(&t.undo(Parameters(Steps { steps: Some(2) })).await);
    assert_eq!(undone["undone"][0], "paint liquid");
    assert_eq!(undone["undone"][1], "paint terrain");
    let bad = t
        .set_terrain_slot(Parameters(SetTerrainSlot {
            slot: 5,
            texture: Some(hash().as_str().into()),
            color: None,
            remove: None,
            layer: None,
            above: None,
        }))
        .await;
    assert_eq!(bad.is_error, Some(true), "no gaps between slots");
    // A fifth and sixth slot, then one removed.
    for slot in 3..=6 {
        json_of(
            &t.set_terrain_slot(Parameters(SetTerrainSlot {
                slot,
                texture: Some(hash().as_str().into()),
                color: None,
                remove: None,
                layer: None,
                above: None,
            }))
            .await,
        );
    }
    let map = json_of(&t.get_map().await);
    assert_eq!(
        map["current_level"]["terrain_slots"]
            .as_array()
            .unwrap()
            .len(),
        6
    );
    let removed = json_of(
        &t.set_terrain_slot(Parameters(SetTerrainSlot {
            slot: 6,
            texture: None,
            color: None,
            remove: Some(true),
            layer: None,
            above: None,
        }))
        .await,
    );
    assert_eq!(removed["slots"], 5);
    // A plain colour slot.
    json_of(
        &t.set_terrain_slot(Parameters(SetTerrainSlot {
            slot: 6,
            texture: None,
            color: Some("#c8b48c".into()),
            remove: None,
            layer: None,
            above: None,
        }))
        .await,
    );
    let map = json_of(&t.get_map().await);
    assert_eq!(map["current_level"]["terrain_colors"][5], "#c8b48c");
    let fill_id = fill["id"].as_str().unwrap().to_string();
    json_of(
        &t.delete_elements(Parameters(DeleteElements {
            kind: "fills".into(),
            ids: vec![fill_id],
        }))
        .await,
    );
    assert_eq!(listed(&t, "fills").await, json!([]));
}

#[tokio::test]
async fn notes_lights_and_doors_are_edited() {
    let t = tools();
    let note = json_of(
        &t.add_note(Parameters(AddNote {
            x: 2.0,
            y: 3.0,
            key: None,
            title: Some("Crypt".into()),
            read_aloud: None,
            gm_notes: Some("A ghoul waits.".into()),
        }))
        .await,
    );
    json_of(
        &t.edit_note(Parameters(EditNote {
            id: note["id"].as_str().unwrap().into(),
            key: Some("A1".into()),
            title: None,
            read_aloud: None,
            gm_notes: None,
            position: Some([5.0, 5.0]),
        }))
        .await,
    );
    let notes = listed(&t, "notes").await;
    assert_eq!(notes[0]["key"], "A1");
    assert_eq!(notes[0]["title"], "Crypt");
    assert_eq!(notes[0]["x"], 5.0);
    json_of(
        &t.draw_wall(Parameters(DrawWall {
            points: vec![[0.0, 2.0], [6.0, 2.0]],
            closed: None,
            blocks: None,
            texture: None,
            thickness: None,
            shadow: None,
        }))
        .await,
    );
    let door = json_of(
        &t.add_door(Parameters(AddDoor {
            x: 3.0,
            y: 2.0,
            kind: None,
            width: None,
            sound: Some("woodCreaky".into()),
        }))
        .await,
    );
    json_of(
        &t.edit_door(Parameters(EditDoor {
            id: door["id"].as_str().unwrap().into(),
            kind: Some("secret".into()),
            open: Some(true),
            broken: None,
            width: Some(2.0),
            sound: Some("metal".into()),
        }))
        .await,
    );
    let doors = listed(&t, "doors").await;
    assert_eq!(doors[0]["kind"], "secret");
    assert_eq!(doors[0]["sound"], "metal");
    let ends = &doors[0]["ends"];
    let width = ends[1][0].as_f64().unwrap() - ends[0][0].as_f64().unwrap();
    assert_eq!(width.abs(), 2.0);
    assert_eq!(doors[0]["state"], "open");
    json_of(
        &t.edit_door(Parameters(EditDoor {
            id: door["id"].as_str().unwrap().into(),
            kind: None,
            open: None,
            broken: Some(true),
            width: None,
            sound: None,
        }))
        .await,
    );
    assert_eq!(listed(&t, "doors").await[0]["state"], "broken");
    let light = json_of(
        &t.add_light(Parameters(AddLight {
            x: 3.0,
            y: 4.0,
            bright: None,
            dim: None,
            color: None,
            angle: None,
            rotation: None,
            animation: None,
            animation_speed: None,
            animation_intensity: None,
        }))
        .await,
    );
    json_of(
        &t.edit_light(Parameters(EditLight {
            id: light["id"].as_str().unwrap().into(),
            position: None,
            bright: Some(9.0),
            dim: Some(6.0),
            color: Some("#ff8800".into()),
            on: Some(false),
            angle: Some(90.0),
            rotation: Some(270.0),
            animation: Some("fairy".into()),
            animation_speed: Some(2.0),
            animation_intensity: None,
        }))
        .await,
    );
    let lights = listed(&t, "lights").await;
    assert_eq!(
        (lights[0]["angle"].clone(), lights[0]["rotation"].clone()),
        (json!(90.0), json!(270.0)),
        "a beam pointing right"
    );
    assert_eq!(lights[0]["dim"], 6.0);
    assert_eq!(
        lights[0]["animation"],
        json!({ "type": "fairy", "speed": 2, "intensity": 5 })
    );
    assert_eq!(lights[0]["bright"], 6.0, "bright never exceeds dim");
    assert_eq!(lights[0]["color"], "#ff8800");
    assert_eq!(lights[0]["on"], false);
}

#[tokio::test]
async fn objects_are_selected() {
    let t = tools();
    let placed = json_of(
        &t.place_object(Parameters(PlaceObject {
            asset: hash().as_str().into(),
            x: 1.0,
            y: 1.0,
            rotation: None,
            scale: None,
            color: None,
            layer: None,
            on_wall: None,
        }))
        .await,
    );
    let id = placed["id"].as_str().unwrap().to_string();
    json_of(
        &t.select_objects(Parameters(SelectObjects {
            ids: vec![id.clone()],
        }))
        .await,
    );
    let map = json_of(&t.get_map().await);
    assert_eq!(map["selected_objects"], json!([id]));
}

#[tokio::test]
async fn the_map_is_resized_and_its_grid_changed() {
    let t = tools();
    let map = json_of(
        &t.set_map(Parameters(SetMap {
            width: Some(20.0),
            height: None,
            grid: Some("hex_row".into()),
            cell_size: None,
            darkness: Some(0.7),
        }))
        .await,
    );
    assert_eq!(map["size_cells"][0], 20.0);
    assert_eq!(map["grid"]["kind"], "HexRow");
    let undone = json_of(&t.undo(Parameters(Steps { steps: None })).await);
    assert_eq!(undone["undone"][0], "change map", "one step");
    let map = json_of(&t.get_map().await);
    assert_eq!(map["grid"]["kind"], "Square");
    let bad = t
        .set_map(Parameters(SetMap {
            width: Some(0.0),
            height: None,
            grid: None,
            cell_size: None,
            darkness: None,
        }))
        .await;
    assert_eq!(bad.is_error, Some(true));
}

#[tokio::test]
async fn scattering_places_copies_on_a_named_layer() {
    let t = tools();
    let scattered = json_of(
        &t.scatter_objects(Parameters(ScatterObjects {
            assets: vec![hash().as_str().into()],
            colors: None,
            points: vec![[10.0, 10.0], [20.0, 10.0]],
            separate: None,
            radius: Some(3.0),
            density: Some(0.5),
            scale_jitter: None,
            seed: Some(7),
            layer: Some("overhead".into()),
            erase: None,
        }))
        .await,
    );
    let placed = scattered["placed"].as_u64().unwrap();
    assert!(placed > 5, "{placed}");
    let listed = json_of(
        &t.list_objects(Parameters(ListObjects {
            offset: None,
            limit: None,
        }))
        .await,
    );
    assert_eq!(listed["objects"][0]["layer"], "Overhead");
    let unknown = t
        .scatter_objects(Parameters(ScatterObjects {
            assets: vec![hash().as_str().into()],
            colors: None,
            points: vec![[1.0, 1.0]],
            separate: None,
            radius: None,
            density: None,
            scale_jitter: None,
            seed: None,
            layer: Some("Cellar".into()),
            erase: None,
        }))
        .await;
    assert_eq!(unknown.is_error, Some(true), "no such layer");
}

#[tokio::test]
async fn separate_points_scatter_clumps_not_a_stroke() {
    let t = tools();
    let scatter = |separate| ScatterObjects {
        assets: vec![hash().as_str().into()],
        colors: None,
        points: vec![[5.0, 5.0], [25.0, 5.0]],
        separate,
        radius: Some(1.0),
        density: Some(1.0),
        scale_jitter: None,
        seed: Some(3),
        layer: None,
        erase: None,
    };
    let clumps = json_of(&t.scatter_objects(Parameters(scatter(Some(true)))).await);
    let clumps = clumps["placed"].as_u64().unwrap();
    assert!((2..=8).contains(&clumps), "about 2 × 3.14 copies: {clumps}");
    let listed = json_of(
        &t.list_objects(Parameters(ListObjects {
            offset: None,
            limit: None,
        }))
        .await,
    );
    for o in listed["objects"].as_array().unwrap() {
        let x = o["x"].as_f64().unwrap();
        assert!(
            (x - 5.0).abs() <= 1.0 || (x - 25.0).abs() <= 1.0,
            "nothing between the points: {x}"
        );
    }
    json_of(&t.undo(Parameters(Steps { steps: Some(1) })).await);
    let stroke = json_of(&t.scatter_objects(Parameters(scatter(None))).await);
    assert!(
        stroke["placed"].as_u64().unwrap() > clumps * 3,
        "a stroke fills the line between: {stroke}"
    );
}

#[tokio::test]
async fn levels_are_renamed_and_removed_and_layers_hidden() {
    let t = tools();
    json_of(
        &t.add_level(Parameters(AddLevel {
            name: "Attic".into(),
            below: None,
            switch_to: None,
        }))
        .await,
    );
    json_of(
        &t.edit_level(Parameters(EditLevel {
            name: "attic".into(),
            new_name: Some("Loft".into()),
            elevation: None,
            height: None,
            remove_terrain: None,
            remove_liquids: None,
            remove: None,
        }))
        .await,
    );
    let map = json_of(&t.get_map().await);
    assert_eq!(map["levels"][1]["name"], "Loft");
    json_of(
        &t.edit_level(Parameters(EditLevel {
            name: "Loft".into(),
            new_name: None,
            elevation: None,
            height: None,
            remove_terrain: None,
            remove_liquids: None,
            remove: Some(true),
        }))
        .await,
    );
    let map = json_of(&t.get_map().await);
    assert_eq!(map["levels"].as_array().unwrap().len(), 1);
    json_of(
        &t.set_layer(Parameters(SetLayer {
            name: "Overhead".into(),
            visible: false,
        }))
        .await,
    );
    let map = json_of(&t.get_map().await);
    let overhead = map["layers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["name"] == "Overhead")
        .unwrap();
    assert_eq!(overhead["visible"], false);
}

#[tokio::test]
async fn assets_are_previewed_as_named_thumbnails() {
    let t = tools();
    let shown = t
        .preview_assets(Parameters(PreviewAssets {
            assets: vec![hash().as_str().into()],
            size: Some(32),
        }))
        .await;
    assert_ne!(shown.is_error, Some(true), "{shown:?}");
    let label = &shown.content[0].as_text().unwrap().text;
    assert!(label.starts_with("Barrel"), "{label}");
    assert!(shown.content[1].as_image().is_some());
    let none = t
        .preview_assets(Parameters(PreviewAssets {
            assets: vec![],
            size: None,
        }))
        .await;
    assert_eq!(none.is_error, Some(true));
}

#[tokio::test]
async fn an_asset_s_file_is_located() {
    let t = tools();
    let places = json_of(
        &t.asset_location(Parameters(LocateAsset {
            asset: hash().as_str().into(),
        }))
        .await,
    );
    assert_eq!(
        places,
        json!([{
            "pack": "test",
            "pack_name": "Test Pack",
            "file": "/packs/test.dungeondraft_pack",
            "inside": "textures/objects/Barrel.png",
        }])
    );
    let unknown = t
        .asset_location(Parameters(LocateAsset {
            asset: sconce().as_str().into(),
        }))
        .await;
    assert_eq!(unknown.is_error, Some(true));
    let junk = t
        .asset_location(Parameters(LocateAsset {
            asset: "barrel".into(),
        }))
        .await;
    assert_eq!(junk.is_error, Some(true));
}

#[tokio::test]
async fn the_library_is_summarized() {
    let t = tools();
    let overview = json_of(
        &t.asset_overview(Parameters(AssetOverview {
            query: None,
            category: None,
            tag_set: None,
        }))
        .await,
    );
    assert_eq!(overview["assets"], 1);
    assert_eq!(overview["categories"]["objects"], 1);
    assert_eq!(overview["tag_sets"]["Furniture"], 1);
    let set = json_of(
        &t.asset_overview(Parameters(AssetOverview {
            query: None,
            category: None,
            tag_set: Some("furniture".into()),
        }))
        .await,
    );
    assert_eq!(set["tags"]["Barrels"], 1);
    let first = set["tags"].as_object().unwrap().keys().next().unwrap();
    assert_eq!(first, "Barrels", "busiest first");
}

#[tokio::test]
async fn wall_mounted_assets_hang_on_walls() {
    let t = tools();
    json_of(
        &t.draw_wall(Parameters(DrawWall {
            points: vec![[0.0, 2.0], [6.0, 2.0]],
            closed: None,
            blocks: None,
            texture: None,
            thickness: None,
            shadow: None,
        }))
        .await,
    );
    let place = |y: f64, on_wall| PlaceObject {
        asset: sconce().as_str().into(),
        x: 3.0,
        y,
        rotation: Some(45.0),
        scale: None,
        color: None,
        layer: None,
        on_wall,
    };
    // Below the wall: flush against it (half its depth away), its top
    // (the side mounted on the wall) towards the wall.
    let hung = json_of(&t.place_object(Parameters(place(2.6, None))).await);
    assert_eq!(hung["hung_on_wall"], true);
    assert_eq!(hung["y"], 2.25);
    assert_eq!(hung["rotation"], 0.0);
    let above = json_of(&t.place_object(Parameters(place(1.5, None))).await);
    assert_eq!(above["y"], 1.75);
    assert_eq!(above["rotation"], 180.0);
    let free = json_of(&t.place_object(Parameters(place(2.6, Some(false)))).await);
    assert_eq!(free["hung_on_wall"], false);
    assert_eq!(free["rotation"], 45.0);
    let far = json_of(&t.place_object(Parameters(place(5.0, None))).await);
    assert_eq!(far["hung_on_wall"], false, "too far from the wall");
}

/// A fresh directory for files a test writes.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mapsloth-mcp-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[tokio::test]
async fn walls_paths_fills_and_portals_are_edited() {
    let t = tools();
    let wall = json_of(
        &t.draw_wall(Parameters(DrawWall {
            points: vec![[0.0, 0.0], [4.0, 0.0]],
            closed: None,
            blocks: None,
            texture: None,
            thickness: None,
            shadow: None,
        }))
        .await,
    );
    json_of(
        &t.edit_wall(Parameters(EditWall {
            id: wall["id"].as_str().unwrap().into(),
            points: Some(vec![[0.0, 0.0], [6.0, 0.0], [6.0, 3.0]]),
            blocks: Some("terrain".into()),
            texture: None,
            thickness: None,
            shadow: None,
            one_way: Some("left".into()),
            proximity: Some("near".into()),
            proximity_distance: Some(3.0),
        }))
        .await,
    );
    let walls = listed(&t, "walls").await;
    assert_eq!(walls[0]["points"].as_array().unwrap().len(), 3);
    assert_eq!(walls[0]["blocks"], "terrain");
    assert_eq!(walls[0]["one_way"], "left");
    assert_eq!(
        walls[0]["proximity"],
        json!({ "mode": "near", "distance": 3.0 })
    );
    let undone = json_of(&t.undo(Parameters(Steps { steps: None })).await);
    assert_eq!(undone["undone"], json!(["edit wall"]), "one step");
    let texture = hash().as_str().to_string();
    json_of(
        &t.edit_wall(Parameters(EditWall {
            id: wall["id"].as_str().unwrap().into(),
            points: None,
            blocks: None,
            texture: Some(texture.clone()),
            thickness: Some(0.4),
            shadow: Some(true),
            one_way: None,
            proximity: None,
            proximity_distance: None,
        }))
        .await,
    );
    assert_eq!(listed(&t, "walls").await[0]["thickness"], 0.4);
    assert_eq!(listed(&t, "walls").await[0]["shadow"], true);
    json_of(
        &t.edit_wall(Parameters(EditWall {
            id: wall["id"].as_str().unwrap().into(),
            points: None,
            blocks: None,
            texture: None,
            thickness: Some(0.0),
            shadow: Some(true),
            one_way: None,
            proximity: None,
            proximity_distance: None,
        }))
        .await,
    );
    assert_ne!(
        listed(&t, "walls").await[0]["thickness"],
        0.4,
        "0: back to the texture's thickness"
    );

    let path = json_of(
        &t.draw_path(Parameters(DrawPath {
            layer: None,
            texture: texture.clone(),
            points: vec![[0.0, 5.0], [8.0, 5.0]],
            width: None,
        }))
        .await,
    );
    json_of(
        &t.edit_path(Parameters(EditPath {
            layer: None,
            id: path["id"].as_str().unwrap().into(),
            points: None,
            width: Some(3.0),
            texture: None,
            smooth: Some(false),
            fade: None,
            closed: None,
        }))
        .await,
    );
    assert_eq!(listed(&t, "paths").await[0]["width"], 3.0);

    let fill = json_of(
        &t.add_fill(Parameters(AddFill {
            rotation: None,
            texture,
            polygon: None,
            rect: Some([0.0, 0.0, 2.0, 2.0]),
            scale: None,
            color: Some("#ff0000".into()),
            layer: None,
        }))
        .await,
    );
    json_of(
        &t.edit_fill(Parameters(EditFill {
            rotation: Some(450.0),
            shade: Some(0.25),
            id: fill["id"].as_str().unwrap().into(),
            polygon: None,
            rect: Some([1.0, 1.0, 5.0, 5.0]),
            texture: None,
            scale: Some(0.5),
            color: Some("none".into()),
        }))
        .await,
    );
    let edited = listed(&t, "fills").await[0].clone();
    assert_eq!(edited["polygon"][2], json!([6.0, 6.0]));
    assert_eq!(edited["rotation"], 90.0);
    assert_eq!(edited["shade"], 0.25);

    let portal = json_of(
        &t.add_portal(Parameters(AddPortal {
            entrance: [1.0, 1.0, 1.0, 1.0],
            target: None,
            target_level: None,
            label: None,
            trigger: None,
        }))
        .await,
    );
    let id = portal["id"].as_str().unwrap().to_string();
    let edit = |target, unlink| EditPortal {
        id: id.clone(),
        label: Some("Well".into()),
        trigger: Some("gm".into()),
        entrance: None,
        target,
        unlink,
        bidirectional: Some(false),
        active: None,
    };
    json_of(
        &t.edit_portal(Parameters(edit(Some([9.0, 9.0, 1.0, 1.0]), None)))
            .await,
    );
    let portals = listed(&t, "portals").await;
    assert_eq!(portals[0]["label"], "Well");
    assert_eq!(portals[0]["trigger"], "gm");
    assert_eq!(portals[0]["target"]["area"], json!([9.0, 9.0, 1.0, 1.0]));
    json_of(&t.edit_portal(Parameters(edit(None, Some(true)))).await);
    assert!(listed(&t, "portals").await[0]["target"].is_null());
}

#[tokio::test]
async fn prefabs_are_saved_listed_and_stamped() {
    let t = tools();
    let placed = json_of(
        &t.place_object(Parameters(PlaceObject {
            asset: hash().as_str().into(),
            x: 3.0,
            y: 3.0,
            rotation: None,
            scale: None,
            color: None,
            layer: None,
            on_wall: None,
        }))
        .await,
    );
    let saved = json_of(
        &t.save_prefab(Parameters(SavePrefab {
            name: "Barrel pile".into(),
            objects: vec![placed["id"].as_str().unwrap().into()],
            lights: None,
        }))
        .await,
    );
    assert_eq!(saved["name"], "Barrel pile");
    let list = json_of(&t.list_prefabs().await);
    assert_eq!(list[0]["name"], "Barrel pile");
    let stamped = json_of(
        &t.stamp_prefab(Parameters(StampPrefab {
            prefab: "barrel pile".into(),
            x: 10.0,
            y: 10.0,
            rotation: None,
            layer: None,
        }))
        .await,
    );
    assert_eq!(stamped["objects"].as_array().unwrap().len(), 1);
    let missing = t
        .stamp_prefab(Parameters(StampPrefab {
            prefab: "Tower".into(),
            x: 0.0,
            y: 0.0,
            rotation: None,
            layer: None,
        }))
        .await;
    assert_eq!(missing.is_error, Some(true));
}

#[tokio::test]
async fn maps_are_saved_opened_created_and_exported_without_losing_work() {
    let t = tools();
    let dir = scratch("files");
    let file = dir.join("tavern.slothmap");
    let save = |path: Option<&Path>, overwrite| SaveMap {
        path: path.map(|p| p.display().to_string()),
        overwrite,
    };
    let no_file = t.save_map(Parameters(save(None, None))).await;
    assert_eq!(no_file.is_error, Some(true), "nowhere to save yet");
    let wrong = t
        .save_map(Parameters(save(Some(&dir.join("x.png")), None)))
        .await;
    assert_eq!(wrong.is_error, Some(true), "only .slothmap");
    json_of(&t.save_map(Parameters(save(Some(&file), None))).await);
    let map = json_of(&t.get_map().await);
    assert_eq!(map["file"]["unsaved_changes"], false);
    assert_eq!(map["file"]["path"], file.display().to_string());

    // Unsaved changes are never dropped unless asked to.
    json_of(
        &t.add_note(Parameters(AddNote {
            x: 1.0,
            y: 1.0,
            key: None,
            title: None,
            read_aloud: None,
            gm_notes: None,
        }))
        .await,
    );
    let new = |discard_changes| NewMap {
        width: 10.0,
        height: 8.0,
        discard_changes,
    };
    let refused = t.new_map(Parameters(new(None))).await;
    assert_eq!(refused.is_error, Some(true));
    json_of(&t.new_map(Parameters(new(Some(true)))).await);
    assert_eq!(
        json_of(&t.get_map().await)["size_cells"],
        json!([10.0, 8.0])
    );

    // Another file is only replaced when asked to.
    let other = dir.join("other.slothmap");
    std::fs::write(&other, b"").unwrap();
    let kept = t.save_map(Parameters(save(Some(&other), None))).await;
    assert_eq!(kept.is_error, Some(true));
    json_of(&t.save_map(Parameters(save(Some(&other), Some(true)))).await);

    json_of(
        &t.open_map(Parameters(OpenMap {
            path: file.display().to_string(),
            discard_changes: None,
        }))
        .await,
    );
    let map = json_of(&t.get_map().await);
    assert_eq!(map["file"]["path"], file.display().to_string());
    assert_eq!(map["size_cells"], json!([40.0, 30.0]));

    let export = |path: PathBuf, overwrite| ExportMap {
        path: path.display().to_string(),
        images: None,
        pixels_per_cell: Some(10),
        overwrite,
    };
    let unknown = t
        .export_map(Parameters(export(dir.join("map.xyz"), None)))
        .await;
    let text = &unknown.content[0].as_text().unwrap().text;
    assert!(text.contains("Text (.txt)"), "{text}");
    let out = dir.join("map.txt");
    for (images, answer) in [("bmp", "png, webp or jpg"), ("webp", "no choice")] {
        let mut asked = export(out.clone(), None);
        asked.images = Some(images.into());
        let refused = t.export_map(Parameters(asked)).await;
        let text = &refused.content[0].as_text().unwrap().text;
        assert!(text.contains(answer), "{text}");
    }
    // An earlier export of another format left an image of the same name
    // in the folder: the export would replace it, so it asks first.
    let folder = dir.join("map");
    let image = folder.join("map.png");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(&image, "earlier").unwrap();
    let blocked = t.export_map(Parameters(export(out.clone(), None))).await;
    assert_eq!(blocked.is_error, Some(true), "the image exists");
    let text = &blocked.content[0].as_text().unwrap().text;
    assert!(text.contains(&image.display().to_string()), "{text}");
    assert_eq!(std::fs::read_to_string(&image).unwrap(), "earlier", "kept");
    std::fs::remove_file(&image).unwrap();

    let exported = json_of(&t.export_map(Parameters(export(out.clone(), None))).await);
    // Into a folder of its own.
    let written = folder.join("map.txt");
    // The map it was made from is saved beside it.
    let copy = folder.join("map.slothmap");
    assert_eq!(
        exported["files"],
        json!([
            image.display().to_string(),
            copy.display().to_string(),
            written.display().to_string()
        ])
    );
    assert_eq!(std::fs::read_to_string(&written).unwrap(), "1");
    assert_eq!(exported["map_file"], json!(copy.display().to_string()));
    assert!(t.ports.maps.load(&copy).is_ok(), "saved");
    let again = t.export_map(Parameters(export(out.clone(), None))).await;
    assert_eq!(again.is_error, Some(true), "exists");
    json_of(&t.export_map(Parameters(export(out, Some(true)))).await);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn the_map_is_printed_as_a_pdf_at_the_scale_asked_for() {
    let t = tools();
    let dir = std::env::temp_dir().join(format!("mapsloth-mcp-print-{}", std::process::id()));
    let path = dir.join("poster.pdf");
    let print = || PrintMap {
        path: path.display().to_string(),
        dpi: Some(150),
        ..PrintMap::default()
    };
    // 40 × 30 cells at an inch each: 1016 × 762 mm.
    let printed = json_of(&t.print_map(Parameters(print())).await);
    assert_eq!(printed["posters"][0]["square_mm"], 25.4);
    assert!(printed["sheets"].as_u64().unwrap() > 12);
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        printed["pages"].to_string()
    );
    let refused = t.print_map(Parameters(print())).await;
    assert_eq!(refused.is_error, Some(true), "exists");

    let one_sheet = PrintMap {
        fit: Some(true),
        paper: Some("letter".into()),
        overwrite: Some(true),
        ..print()
    };
    let printed = json_of(&t.print_map(Parameters(one_sheet)).await);
    assert_eq!(printed["sheets"], 1);
    assert_eq!(printed["print_both_sides"], false);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn prints_that_make_no_sense_are_refused() {
    let t = tools();
    let path = std::env::temp_dir().join("mapsloth-mcp-never.pdf");
    let level = |name: &str, side: &str, roof| PrintLevel {
        level: name.into(),
        side: Some(side.into()),
        roof_overlay: Some(roof),
    };
    let ground = json_of(&t.get_map().await)["levels"][0]["name"]
        .as_str()
        .unwrap()
        .to_string();
    let print = || PrintMap {
        path: path.display().to_string(),
        ..PrintMap::default()
    };
    let levels = |levels| PrintMap {
        levels: Some(levels),
        ..print()
    };
    let cases = [
        (
            PrintMap {
                path: "poster.pdf".into(),
                ..print()
            },
            "absolute",
        ),
        (
            PrintMap {
                fit: Some(true),
                square_mm: Some(20.0),
                ..print()
            },
            "either",
        ),
        (
            PrintMap {
                paper: Some("B5".into()),
                ..print()
            },
            "Letter",
        ),
        (
            PrintMap {
                dpi: Some(1200),
                ..print()
            },
            "150",
        ),
        (
            PrintMap {
                poster: Some("A4".into()),
                ..print()
            },
            "needs",
        ),
        (levels(vec![level("Attic", "front", false)]), "no level"),
        (levels(vec![level(&ground, "overlay", false)]), "below"),
        (levels(vec![level(&ground, "front", true)]), "no roof"),
        (
            levels(vec![
                level(&ground, "front", false),
                level(&ground, "back", false),
            ]),
            "twice",
        ),
    ];
    for (asked, answer) in cases {
        let refused = t.print_map(Parameters(asked)).await;
        assert_eq!(refused.is_error, Some(true));
        let text = &refused.content[0].as_text().unwrap().text;
        assert!(text.contains(answer), "{text}");
    }
    assert!(!path.exists());
}

#[tokio::test]
async fn layers_are_added_edited_filled_and_removed() {
    let t = tools();
    let names = |m: &Value| -> Vec<String> {
        m["layers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l["name"].as_str().unwrap().to_string())
            .collect()
    };
    let added = json_of(
        &t.add_layer(Parameters(AddLayer {
            name: "Roofs".into(),
            kind: Some("overhead".into()),
            above: Some("Overhead".into()),
            tiles: None,
        }))
        .await,
    );
    assert_eq!(
        names(&added),
        ["Floor", "Objects", "Overhead", "Roofs", "GM"]
    );
    let fill = json_of(
        &t.add_fill(Parameters(AddFill {
            rotation: None,
            texture: hash().as_str().into(),
            polygon: None,
            rect: Some([1.0, 1.0, 2.0, 2.0]),
            scale: None,
            color: None,
            layer: Some("roofs".into()),
        }))
        .await,
    );
    let edited = json_of(
        &t.edit_layer(Parameters(EditLayer {
            name: "Roofs".into(),
            new_name: Some("Thatch".into()),
            kind: None,
            visible: None,
            locked: None,
            opacity: Some(0.5),
            move_by: Some(-1),
            remove: None,
            tiles: None,
        }))
        .await,
    );
    assert_eq!(
        names(&edited),
        ["Floor", "Objects", "Thatch", "Overhead", "GM"]
    );
    let placed = json_of(
        &t.place_object(Parameters(PlaceObject {
            asset: hash().as_str().into(),
            x: 1.0,
            y: 1.0,
            rotation: None,
            scale: None,
            color: None,
            layer: None,
            on_wall: None,
        }))
        .await,
    );
    let moved = json_of(
        &t.move_to_layer(Parameters(MoveToLayer {
            paths: None,
            layer: "Thatch".into(),
            objects: Some(vec![placed["id"].as_str().unwrap().into()]),
            fills: None,
        }))
        .await,
    );
    assert_eq!(moved["moved"], 1);
    let removed = json_of(
        &t.edit_layer(Parameters(EditLayer {
            name: "Thatch".into(),
            new_name: None,
            kind: None,
            visible: None,
            locked: None,
            opacity: None,
            move_by: None,
            remove: Some(true),
            tiles: None,
        }))
        .await,
    );
    assert_eq!(names(&removed), ["Floor", "Objects", "Overhead", "GM"]);
    // Its content moved down onto Objects.
    let fills = listed(&t, "fills").await;
    assert_eq!(fills[0]["id"], fill["id"]);
    let objects = json_of(
        &t.list_objects(Parameters(ListObjects {
            offset: None,
            limit: None,
        }))
        .await,
    );
    assert_eq!(objects["objects"][0]["layer"], "Objects");
}

#[tokio::test]
async fn a_screenshot_is_a_png() {
    let t = tools();
    let shot = t
        .screenshot(Parameters(Screenshot {
            pixels_per_cell: Some(8),
            area: Some([0.0, 0.0, 4.0, 3.0]),
            overlay: None,
            lighting: None,
        }))
        .await;
    assert_ne!(shot.is_error, Some(true), "{shot:?}");
    let text = &shot.content[1].as_text().unwrap().text;
    assert!(text.starts_with("32×24 px"), "{text}");
}

#[tokio::test]
async fn a_close_up_of_a_large_map_keeps_its_detail() {
    let t = tools();
    json_of(
        &t.set_map(Parameters(SetMap {
            width: Some(200.0),
            height: Some(200.0),
            grid: None,
            cell_size: None,
            darkness: None,
        }))
        .await,
    );
    let shot = t
        .screenshot(Parameters(Screenshot {
            pixels_per_cell: Some(100),
            area: Some([100.5, 100.0, 10.0, 10.0]),
            overlay: None,
            lighting: Some(true),
        }))
        .await;
    assert_ne!(shot.is_error, Some(true), "{shot:?}");
    let text = &shot.content[1].as_text().unwrap().text;
    assert!(
        text.starts_with("1000×1000 px, 100 px per cell, top-left at cell (100.5, 100)"),
        "only the area is baked, at the asked detail: {text}"
    );
}

#[tokio::test]
async fn objects_are_recoloured_deleted_and_the_deletion_redone() {
    let t = tools();
    let place = |asset: ContentHash, x: f64| PlaceObject {
        asset: asset.as_str().to_string(),
        x,
        y: 4.5,
        rotation: None,
        scale: None,
        color: None,
        layer: None,
        on_wall: Some(false),
    };
    let mut ids = Vec::new();
    for (asset, x) in [(hash(), 3.5), (sconce(), 6.5)] {
        let placed = json_of(&t.place_object(Parameters(place(asset, x))).await);
        ids.push(placed["id"].as_str().unwrap().to_string());
    }
    let objects = |map: Value| map["current_level"]["objects"].clone();

    let recolor = |color: &str| RecolorObjects {
        ids: ids.clone(),
        color: Some(color.into()),
    };
    let recolored = json_of(&t.recolor_objects(Parameters(recolor("#ff0000"))).await);
    assert_eq!(recolored["recolored"], 1, "only the colorable object");
    let refused = t.recolor_objects(Parameters(recolor("crimson-ish"))).await;
    assert_eq!(refused.is_error, Some(true), "not a colour");

    let unknown = t
        .delete_objects(Parameters(ObjectIds {
            ids: vec!["00000000000000000000000000000abc".into()],
        }))
        .await;
    assert_eq!(unknown.is_error, Some(true), "no such object");
    assert_eq!(objects(json_of(&t.get_map().await)), 2, "nothing deleted");

    let deleted = json_of(
        &t.delete_objects(Parameters(ObjectIds { ids: ids.clone() }))
            .await,
    );
    assert_eq!(deleted["deleted"], 2);
    assert_eq!(objects(json_of(&t.get_map().await)), 0);

    json_of(&t.undo(Parameters(Steps { steps: None })).await);
    assert_eq!(objects(json_of(&t.get_map().await)), 2, "one undo step");
    let redone = json_of(&t.redo(Parameters(Steps { steps: Some(3) })).await);
    assert_eq!(
        redone["redone"].as_array().unwrap().len(),
        1,
        "only what was undone"
    );
    assert_eq!(objects(json_of(&t.get_map().await)), 0);
}

#[tokio::test]
async fn paint_sheets_go_under_a_layers_objects_or_over_one_object() {
    let t = tools();
    let set = json_of(
        &t.set_terrain_slot(Parameters(SetTerrainSlot {
            slot: 1,
            texture: None,
            color: Some("#800000".into()),
            remove: None,
            layer: Some("objects".into()),
            above: None,
        }))
        .await,
    );
    assert_eq!(set["slot"], 1);
    json_of(
        &t.paint_terrain(Parameters(PaintTerrain {
            slot: 1,
            points: vec![[3.0, 3.0], [6.0, 3.0]],
            radius: None,
            strength: Some(1.0),
            hardness: None,
            erase: None,
            layer: Some("Objects".into()),
            above: None,
        }))
        .await,
    );
    let map = json_of(&t.get_map().await);
    assert!(
        map["current_level"]["terrain_slots"].is_null(),
        "the ground is untouched"
    );
    let objects = |map: &Value| {
        map["layers"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["name"] == "Objects")
            .unwrap()
            .clone()
    };
    assert_eq!(objects(&map)["paints"][0]["colors"][0], "#800000");
    assert!(objects(&map)["paints"][0]["above"].is_null());
    // A sheet over one placed object: named by the object alone.
    let placed = json_of(
        &t.place_object(Parameters(PlaceObject {
            asset: hash().as_str().into(),
            x: 4.0,
            y: 4.0,
            rotation: None,
            scale: None,
            color: None,
            layer: None,
            on_wall: None,
        }))
        .await,
    );
    let object = placed["id"].as_str().unwrap().to_string();
    json_of(
        &t.set_terrain_slot(Parameters(SetTerrainSlot {
            slot: 1,
            texture: None,
            color: Some("#008000".into()),
            remove: None,
            layer: None,
            above: Some(object.clone()),
        }))
        .await,
    );
    let map = json_of(&t.get_map().await);
    assert_eq!(objects(&map)["paints"][1]["above"], object.as_str());
    let missing = t
        .paint_terrain(Parameters(PaintTerrain {
            slot: 1,
            points: vec![[3.0, 3.0]],
            radius: None,
            strength: None,
            hardness: None,
            erase: None,
            layer: Some("Nowhere".into()),
            above: None,
        }))
        .await;
    assert_eq!(missing.is_error, Some(true));
    let removed = json_of(
        &t.remove_paint(Parameters(RemovePaint {
            layer: None,
            above: Some(object),
        }))
        .await,
    );
    assert_eq!(removed["removed"], true);
}

/// Places the test asset at (x, y) and returns its id.
async fn place_at(t: &MapSlothMcp, x: f64, y: f64) -> String {
    let placed = json_of(
        &t.place_object(Parameters(PlaceObject {
            asset: hash().as_str().into(),
            x,
            y,
            rotation: None,
            scale: None,
            color: None,
            layer: None,
            on_wall: None,
        }))
        .await,
    );
    placed["id"].as_str().unwrap().to_string()
}

/// The ids of the current level's objects, bottom to top.
async fn object_order(t: &MapSlothMcp) -> Vec<String> {
    let listed = json_of(
        &t.list_objects(Parameters(ListObjects {
            offset: None,
            limit: None,
        }))
        .await,
    );
    listed["objects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["id"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn objects_are_reordered_and_duplicated() {
    let t = tools();
    let a = place_at(&t, 3.0, 3.0).await;
    let b = place_at(&t, 3.2, 3.0).await;
    json_of(
        &t.arrange_objects(Parameters(ArrangeObjects {
            ids: vec![a.clone()],
            how: "to_front".into(),
        }))
        .await,
    );
    assert_eq!(object_order(&t).await, vec![b.clone(), a.clone()]);
    let bad = t
        .arrange_objects(Parameters(ArrangeObjects {
            ids: vec![a.clone()],
            how: "sideways".into(),
        }))
        .await;
    assert_eq!(bad.is_error, Some(true));
    let copies = json_of(
        &t.duplicate_objects(Parameters(DuplicateObjects {
            ids: vec![b.clone()],
            dx: Some(2.0),
            dy: None,
        }))
        .await,
    );
    let copy = copies["copies"][0].as_str().unwrap().to_string();
    assert_eq!(
        object_order(&t).await,
        vec![b, copy, a],
        "right above the original"
    );
}

#[tokio::test]
async fn scattered_copies_are_removed_again() {
    let t = tools();
    let scatter = |erase| ScatterObjects {
        assets: vec![hash().as_str().into()],
        colors: None,
        points: vec![[8.0, 8.0], [14.0, 8.0]],
        separate: None,
        radius: Some(3.0),
        density: Some(0.5),
        scale_jitter: None,
        seed: None,
        layer: None,
        erase,
    };
    let placed = json_of(&t.scatter_objects(Parameters(scatter(None))).await);
    assert!(placed["placed"].as_u64().unwrap() > 3);
    let removed = json_of(&t.scatter_objects(Parameters(scatter(Some(true)))).await);
    assert_eq!(removed["removed"], placed["placed"]);
    assert!(object_order(&t).await.is_empty());
}

#[tokio::test]
async fn a_paint_sheet_moves_past_objects() {
    let t = tools();
    let a = place_at(&t, 3.0, 3.0).await;
    let b = place_at(&t, 3.2, 3.0).await;
    json_of(
        &t.set_terrain_slot(Parameters(SetTerrainSlot {
            slot: 1,
            texture: None,
            color: Some("#300000".into()),
            remove: None,
            layer: None,
            above: Some(a.clone()),
        }))
        .await,
    );
    let moved = json_of(
        &t.move_paint(Parameters(MovePaint {
            layer: None,
            above: Some(a.clone()),
            direction: "up".into(),
        }))
        .await,
    );
    assert_eq!(
        (moved["moved"].clone(), moved["above"].clone()),
        (json!(true), json!(b))
    );
    let missing = t
        .move_paint(Parameters(MovePaint {
            layer: None,
            above: Some(a),
            direction: "up".into(),
        }))
        .await;
    assert_eq!(missing.is_error, Some(true), "no sheet above a any more");
}

#[tokio::test]
async fn overlapping_walls_are_found_and_fixed() {
    let t = tools();
    for points in [vec![[2.0, 2.0], [10.0, 2.0]], vec![[4.0, 2.0], [8.0, 2.0]]] {
        json_of(
            &t.draw_wall(Parameters(DrawWall {
                points,
                closed: None,
                blocks: None,
                texture: None,
                thickness: None,
                shadow: None,
            }))
            .await,
        );
    }
    let checked = json_of(&t.check_walls(Parameters(CheckWalls { fix: None })).await);
    assert_eq!(
        checked["overlaps"].as_array().unwrap().len(),
        1,
        "{checked}"
    );
    let fixed = json_of(
        &t.check_walls(Parameters(CheckWalls { fix: Some(true) }))
            .await,
    );
    assert_eq!(fixed["fixed"], 1);
    assert!(fixed["overlaps"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn a_portal_is_linked_to_another_maps_portal() {
    // The other map, with one portal to arrive at.
    let path = std::env::temp_dir().join(format!("mapsloth-link-{}.slothmap", std::process::id()));
    let repository = Arc::new(MemorySceneRepository::default());
    let mut ids = SequentialIdGenerator::default();
    for _ in 0..1000 {
        ids.next_id();
    }
    let mut other = Document::new(new_scene(&mut ids));
    let level = other.scene().level.id;
    let area = Rect::spanning(Point::new(1.0, 1.0), Point::new(2.0, 2.0));
    let arrival = portals::add_portal(other.editor_mut(), &mut ids, area, level, None).unwrap();
    portals::edit_portal(other.editor_mut(), arrival, |p| p.label = "Trapdoor".into()).unwrap();
    repository.save(other.scene(), &path).unwrap();
    let t = MapSlothMcp::new(
        fake_host(),
        Arc::new(Ports {
            maps: repository,
            ..test_ports()
        }),
    );
    let portal = json_of(
        &t.add_portal(Parameters(AddPortal {
            entrance: [4.0, 4.0, 1.0, 1.0],
            target: None,
            target_level: None,
            label: Some("Hatch".into()),
            trigger: None,
        }))
        .await,
    );
    let id = portal["id"].as_str().unwrap().to_string();
    let link = |target: Option<&str>| LinkPortal {
        id: id.clone(),
        map: path.to_string_lossy().into_owned(),
        target: target.map(str::to_string),
    };
    let wrong = t.link_portal(Parameters(link(Some("Chimney")))).await;
    assert_eq!(wrong.is_error, Some(true));
    let linked = json_of(&t.link_portal(Parameters(link(Some("trapdoor")))).await);
    assert_eq!(linked["linked"], id.as_str());
    let portals = listed(&t, "portals").await;
    let target = &portals[0]["target"];
    assert!(
        target["portal"].as_str().unwrap().contains("Trapdoor"),
        "{portals}"
    );
    assert!(
        target["map"].as_str().unwrap().ends_with("slothmap"),
        "{portals}"
    );
    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn every_light_on_the_level_is_scaled() {
    let t = tools();
    json_of(
        &t.add_light(Parameters(AddLight {
            x: 3.0,
            y: 3.0,
            bright: Some(2.0),
            dim: Some(4.0),
            color: None,
            angle: None,
            rotation: None,
            animation: None,
            animation_speed: None,
            animation_intensity: None,
        }))
        .await,
    );
    let scaled = json_of(
        &t.scale_lights(Parameters(ScaleLights { factor: 2.0 }))
            .await,
    );
    assert_eq!(scaled["scaled"], 1);
    let lights = listed(&t, "lights").await;
    assert_eq!(lights[0]["dim"], 8.0, "{lights}");
    let bad = t
        .scale_lights(Parameters(ScaleLights { factor: 10.0 }))
        .await;
    assert_eq!(bad.is_error, Some(true));
}

#[tokio::test]
async fn prefabs_are_trimmed_and_deleted() {
    let t = tools();
    let a = place_at(&t, 3.0, 3.0).await;
    json_of(
        &t.save_prefab(Parameters(SavePrefab {
            name: "Crate".into(),
            objects: vec![a],
            lights: None,
        }))
        .await,
    );
    let trimmed = json_of(
        &t.edit_prefab(Parameters(EditPrefab {
            prefab: "crate".into(),
            remove_asset: Some(hash().as_str().into()),
            remove_lights: None,
        }))
        .await,
    );
    assert_eq!(trimmed["objects"], 0);
    json_of(
        &t.delete_prefab(Parameters(DeletePrefab {
            prefab: "Crate".into(),
        }))
        .await,
    );
    assert_eq!(json_of(&t.list_prefabs().await), json!([]));
}

#[tokio::test]
async fn walls_and_other_elements_are_selected() {
    let t = tools();
    let wall = json_of(
        &t.draw_wall(Parameters(DrawWall {
            points: vec![[2.0, 2.0], [6.0, 2.0]],
            closed: None,
            blocks: None,
            texture: None,
            thickness: None,
            shadow: None,
        }))
        .await,
    );
    let id = wall["id"].as_str().unwrap().to_string();
    let selected = json_of(
        &t.select_element(Parameters(SelectElement {
            kind: "walls".into(),
            id: Some(id),
        }))
        .await,
    );
    assert_eq!(selected["selected"], "walls");
    let missing = t
        .select_element(Parameters(SelectElement {
            kind: "door".into(),
            id: Some("ff".into()),
        }))
        .await;
    assert_eq!(missing.is_error, Some(true));
}

/// Tool parameters from JSON, as a client sends them.
fn args<T: DeserializeOwned>(value: Value) -> Parameters<T> {
    Parameters(serde_json::from_value(value).unwrap())
}

/// The error text of a refused call.
fn refusal(result: &CallToolResult) -> String {
    assert_eq!(result.is_error, Some(true), "{result:?}");
    result.content[0].as_text().unwrap().text.clone()
}

#[tokio::test]
async fn values_beyond_the_editors_limits_are_refused() {
    let t = tools();
    let asset = hash().as_str().to_string();
    let far = 1e308;
    let refused = [
        refusal(
            &t.add_light(args(json!({ "x": 3, "y": 3, "dim": far })))
                .await,
        ),
        refusal(
            &t.add_light(args(json!({ "x": 3, "y": 3, "bright": -5 })))
                .await,
        ),
        refusal(&t.add_light(args(json!({ "x": far, "y": 3 }))).await),
        refusal(
            &t.draw_wall(args(json!({ "points": [[far, 0], [0, far]] })))
                .await,
        ),
        refusal(
            &t.draw_wall(args(json!({ "points": [[1, 1], [4, 1]], "thickness": 9 })))
                .await,
        ),
        refusal(
            &t.add_portal(args(json!({ "entrance": [2, 2, far, 1] })))
                .await,
        ),
        refusal(
            &t.paint_liquid(args(json!({ "points": [[1e9, 1e9]] })))
                .await,
        ),
        refusal(
            &t.place_object(args(json!({ "asset": asset, "x": 1, "y": 1, "scale": 0 })))
                .await,
        ),
        refusal(
            &t.edit_layer(args(json!({ "name": "Objects", "opacity": -2 })))
                .await,
        ),
    ];
    assert!(
        refused[0].contains("light radius must be 0 to 400"),
        "{}",
        refused[0]
    );
    assert!(refused[2].contains("coordinates"), "{}", refused[2]);
    assert_eq!(listed(&t, "lights").await, json!([]), "nothing was added");

    // Moving or copying beyond the limits is refused too.
    let placed = json_of(
        &t.place_object(args(json!({ "asset": asset, "x": 1, "y": 1 })))
            .await,
    );
    let id = placed["id"].as_str().unwrap();
    let moved = t
        .transform_objects(args(json!({ "ids": [id], "dx": 15_000 })))
        .await;
    assert!(refusal(&moved).contains("coordinates"));
    let copied = t
        .duplicate_objects(args(json!({ "ids": [id], "dx": 15_000 })))
        .await;
    assert!(refusal(&copied).contains("coordinates"));
}

#[tokio::test]
async fn a_stroke_too_long_is_refused_instead_of_filling_memory() {
    let t = tools();
    // 20 000 cells at the smallest brush: far more dabs than allowed.
    let long = json!({ "points": [[-10_000, 0], [10_000, 0]], "radius": 0.25 });
    let text = refusal(&t.paint_liquid(args(long)).await);
    assert!(text.contains("too long"), "{text}");
    let short = json!({ "points": [[1, 1], [3, 1]] });
    json_of(&t.paint_liquid(args(short)).await);
}

#[tokio::test]
async fn a_close_up_bakes_no_more_than_its_cells_allow() {
    let t = tools();
    // A tenth of a cell across two cells' corner: those 2 × 2 cells are
    // baked, at most 4096 px a side.
    let shot = t
        .screenshot(args(
            json!({ "pixels_per_cell": 100_000, "area": [0.95, 0.95, 0.1, 0.1] }),
        ))
        .await;
    assert_ne!(shot.is_error, Some(true), "{shot:?}");
    let text = &shot.content[1].as_text().unwrap().text;
    let ppc: f64 = text
        .split(", ")
        .nth(1)
        .and_then(|s| s.split(' ').next())
        .and_then(|s| s.parse().ok())
        .unwrap();
    assert!(ppc * 2.0 <= 4096.0, "{text}");
}

/// A VTT world that keeps what was sent to it.
struct FakeVttLink {
    online: bool,
    scenes: Mutex<Vec<String>>,
    folders: Mutex<Vec<VttFolder>>,
    /// The folder each send put its scene in.
    places: Mutex<Vec<Option<String>>>,
    /// The folder (id) a scene is in, by scene id.
    filed: Mutex<Vec<(String, String)>>,
}

impl FakeVttLink {
    fn new(online: bool) -> Self {
        Self {
            online,
            scenes: Mutex::default(),
            folders: Mutex::new(vec![VttFolder {
                path: vec!["Campaign".into()],
                id: "f1".into(),
            }]),
            places: Mutex::default(),
            filed: Mutex::default(),
        }
    }
}

impl VttLink for FakeVttLink {
    fn id(&self) -> &str {
        "fake"
    }
    fn name(&self) -> &str {
        "Fake VTT"
    }
    fn exporter(&self) -> &dyn Exporter {
        &TextExporter
    }
    fn worlds(&self, _: &Connection) -> Result<Vec<World>, LinkError> {
        let world = |id: &str, title: &str, online| World {
            id: id.into(),
            world: id.into(),
            title: title.into(),
            version: "14.367".into(),
            system: "dnd5e".into(),
            online,
        };
        Ok(vec![
            world("campaign", "Campaign", true),
            world("dev", "Dev", self.online),
        ])
    }
    fn scene_id(&self, scene: &Scene) -> String {
        format!("{:?}", scene.id)
    }
    fn scene_state(
        &self,
        _: &Connection,
        world: &World,
        id: &str,
    ) -> Result<SceneState, LinkError> {
        let key = format!("{}/{id}", world.id);
        Ok(if self.scenes.lock().unwrap().contains(&key) {
            SceneState::Sent
        } else if id == "theirs" {
            SceneState::Other
        } else {
            SceneState::Missing
        })
    }
    fn structure(&self, _: &Connection, _: &World) -> Result<VttStructure, LinkError> {
        Ok(VttStructure {
            folders: self.folders.lock().unwrap().clone(),
            scenes: self
                .filed
                .lock()
                .unwrap()
                .iter()
                .map(|(id, folder)| VttScene {
                    id: id.clone(),
                    name: String::new(),
                    folder: Some(folder.clone()),
                })
                .collect(),
        })
    }
    fn create_folder(
        &self,
        _: &Connection,
        _: &World,
        name: &str,
        parent: Option<&VttFolder>,
    ) -> Result<VttFolder, LinkError> {
        let mut folders = self.folders.lock().unwrap();
        let mut path = parent.map(|p| p.path.clone()).unwrap_or_default();
        path.push(name.into());
        let folder = VttFolder {
            path,
            id: format!("f{}", folders.len() + 1),
        };
        folders.push(folder.clone());
        Ok(folder)
    }
    fn send(
        &self,
        connection: &Connection,
        to: &Destination<'_>,
        _: &Scene,
        levels: &[LevelBake],
        _: &SeparateArt,
        _: &mut ProgressSteps<'_>,
    ) -> Result<Sent, LinkError> {
        self.places
            .lock()
            .unwrap()
            .push(to.folder.map(str::to_string));
        if let Some(folder) = to.folder {
            let mut filed = self.filed.lock().unwrap();
            filed.retain(|(id, _)| id != to.scene);
            filed.push((to.scene.into(), folder.into()));
        }
        let created = self.scene_state(connection, to.world, to.scene)? == SceneState::Missing;
        self.scenes
            .lock()
            .unwrap()
            .push(format!("{}/{}", to.world.id, to.scene));
        Ok(Sent {
            created,
            images: levels.len(),
            unchanged: 0,
            removed: 0,
        })
    }
}

fn sending_to(link: &Arc<FakeVttLink>) -> MapSlothMcp {
    sending_to_scene(link, None)
}

/// As if the user had sent the map to scene `scene` before.
fn sending_to_scene(link: &Arc<FakeVttLink>, scene: Option<&str>) -> MapSlothMcp {
    let target = VttTarget {
        link: link.clone(),
        connection: Connection {
            url: "http://relay".into(),
            key: "secret".into(),
        },
        world: "dev".into(),
        scene: scene.map(Into::into),
        smaller_images: false,
        options: SceneOptions::default(),
    };
    MapSlothMcp::new(fake_host_sending_to(Some(target)), Arc::new(test_ports()))
}

fn error_text(result: &CallToolResult) -> String {
    assert_eq!(result.is_error, Some(true), "{result:?}");
    result.content[0].as_text().expect("text").text.clone()
}

#[tokio::test]
async fn maps_are_sent_only_to_the_world_the_user_picked() {
    let send = |update| SendMap {
        pixels_per_cell: Some(10),
        update,
        scene_name: None,
        folder: None,
        activate: None,
    };
    // Never picked: nowhere to send.
    let text = error_text(&tools().send_map(Parameters(send(None))).await);
    assert!(text.contains("no VTT world picked"), "{text}");

    let closed = Arc::new(FakeVttLink::new(false));
    let text = error_text(&sending_to(&closed).send_map(Parameters(send(None))).await);
    assert!(text.contains("“Dev” isn't open"), "{text}");
    assert!(closed.scenes.lock().unwrap().is_empty(), "not the campaign");

    let link = Arc::new(FakeVttLink::new(true));
    let t = sending_to(&link);
    let sent = json_of(&t.send_map(Parameters(send(None))).await);
    assert_eq!(sent["world"], "Dev");
    assert_eq!(sent["scene"], "created");
    assert_eq!(sent["images"], 1);
    assert!(!sent.to_string().contains("secret"), "the key stays hidden");
    // Again: only when the user agreed to update it.
    let text = error_text(&t.send_map(Parameters(send(None))).await);
    assert!(text.contains("pass update: true"), "{text}");
    let again = json_of(&t.send_map(Parameters(send(Some(true)))).await);
    assert_eq!(again["scene"], "updated");
    // A scene name renames the map, so the next send keeps it.
    let named = json_of(
        &t.send_map(Parameters(SendMap {
            scene_name: Some(" Raided square ".into()),
            ..send(Some(true))
        }))
        .await,
    );
    assert_eq!(named["scene_name"], "Raided square");
    let kept = json_of(&t.send_map(Parameters(send(Some(true)))).await);
    assert_eq!(kept["scene_name"], "Raided square");
    // Into a nested folder: the missing part is made inside the one there.
    let filed = json_of(
        &t.send_map(Parameters(SendMap {
            folder: Some(" Campaign / Act 1 ".into()),
            ..send(Some(true))
        }))
        .await,
    );
    assert_eq!(filed["folder"], "Campaign / Act 1");
    let folders = link.folders.lock().unwrap().clone();
    assert_eq!(folders.len(), 2, "only Act 1 was missing: {folders:?}");
    assert_eq!(folders[1].path, ["Campaign", "Act 1"]);
    let places = link.places.lock().unwrap().clone();
    assert_eq!(places.last().unwrap().as_deref(), Some("f2"));
    assert_eq!(places[0], None, "no folder: left where it is");
    let again = json_of(&t.send_map(Parameters(send(Some(true)))).await);
    assert_eq!(again["folder"], "Campaign / Act 1", "where it stays");
    let scenes = link.scenes.lock().unwrap();
    assert!(scenes.iter().all(|s| s.starts_with("dev/")), "{scenes:?}");
}

#[tokio::test]
async fn a_scene_mapsloth_did_not_make_is_replaced_only_when_the_user_agreed() {
    let link = Arc::new(FakeVttLink::new(true));
    let t = sending_to_scene(&link, Some("theirs"));
    let send = |update| SendMap {
        pixels_per_cell: Some(10),
        update,
        scene_name: None,
        folder: None,
        activate: None,
    };
    let text = error_text(&t.send_map(Parameters(send(None))).await);
    assert!(text.contains("MapSloth didn't make"), "{text}");
    assert!(link.scenes.lock().unwrap().is_empty());
    let sent = json_of(&t.send_map(Parameters(send(Some(true)))).await);
    assert_eq!(sent["scene"], "updated");
    assert_eq!(*link.scenes.lock().unwrap(), ["dev/theirs"]);
}

#[test]
fn parameters_a_tool_does_not_know_are_refused_not_ignored() {
    // `x`/`y` instead of `position` once moved nothing and said "changed".
    let wrong = serde_json::from_value::<EditLight>(json!({ "id": "1", "x": 2.0, "y": 2.0 }));
    let e = wrong.expect_err("unknown fields refused").to_string();
    assert!(e.contains("unknown field `x`"), "{e}");
    let right = serde_json::from_value::<EditLight>(json!({ "id": "1", "position": [2.0, 2.0] }));
    assert!(right.is_ok());
    // Clients see it in the schema too.
    let schema = serde_json::to_value(schemars::schema_for!(EditLight)).unwrap();
    assert_eq!(schema["additionalProperties"], false, "{schema}");
}

#[tokio::test]
async fn layers_send_their_objects_as_tiles_when_set_to() {
    let t = tools();
    let layer = |map: &Value, name: &str| {
        map["layers"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["name"] == name)
            .cloned()
            .unwrap()
    };
    let map = json_of(&t.get_map().await);
    let gm = layer(&map, "GM");
    assert_eq!(
        (gm["tiles"].clone(), gm["hidden_tiles"].clone()),
        (json!(true), json!(true))
    );
    assert_eq!(layer(&map, "Objects")["tiles"], false);
    json_of(
        &t.edit_layer(args(json!({ "name": "Objects", "tiles": true })))
            .await,
    );
    json_of(
        &t.add_layer(args(
            json!({ "name": "Loot", "kind": "objects", "tiles": true }),
        ))
        .await,
    );
    let map = json_of(&t.get_map().await);
    assert_eq!(layer(&map, "Objects")["tiles"], true);
    assert_eq!(
        (
            layer(&map, "Loot")["tiles"].clone(),
            layer(&map, "Loot")["hidden_tiles"].clone()
        ),
        (json!(true), json!(false))
    );
    // Adding with tiles is one undo step.
    json_of(&t.undo(args(json!({}))).await);
    let map = json_of(&t.get_map().await);
    assert!(
        map["layers"]
            .as_array()
            .unwrap()
            .iter()
            .all(|l| l["name"] != "Loot")
    );
}
