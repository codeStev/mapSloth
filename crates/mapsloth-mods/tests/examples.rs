//! The example mods in `mods/`, as built by `cargo xtask mods`, run by the
//! real runtime: compiled as on the desktop and interpreted as on Android.

use std::{
    collections::HashSet,
    fs,
    io::{Read, Write},
    mem,
    path::{Path, PathBuf},
    slice,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use mapsloth_application::{
    bake::{BakeOptions, bake_levels},
    camera::Camera,
    document::new_scene_of,
    editor::SceneEditor,
    ports::{
        AssetError, AssetFacets, AssetImages, AssetLibrary, AssetLocation, AssetQuery,
        AssetSummary, DecodedImage, IdGenerator, ImportReport, NoAssets, PackInfo,
    },
    progress::Progress,
    selection::Selection,
    snap::{SnapMode, SnapSettings},
    terrain::weights_at,
    testing::EmptyAssetLibrary,
};
use mapsloth_domain::{
    door::{Door, DoorKind},
    fluid::{Fluid, FluidKind},
    geometry::Point,
    note::Note,
    portal::Target,
    scene::{ContentHash, PlacedObject, Scene},
    terrain::Surface,
};
use mapsloth_mods::WasmModRuntime;
use mapsloth_plugin_api::{
    Button, Capability, MapCommand, ModError, ModParts, ModRuntime, Modifiers, PanelEvent,
    PointerEvent, PointerKind, PointerPhase, Shape, Tool, ToolContext, ToolView, Widget,
};
use tempfile::TempDir;
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

/// Ids counted up, the same count for maps and mods.
struct Counting;

static LAST_ID: AtomicU64 = AtomicU64::new(1000);

impl IdGenerator for Counting {
    fn next_id(&mut self) -> u128 {
        LAST_ID.fetch_add(1, Ordering::Relaxed).into()
    }
}

struct NoImages;

impl AssetImages for NoImages {
    fn decode(&self, _: &ContentHash, _: u32) -> Result<DecodedImage, AssetError> {
        Err(AssetError::Io("no images here".into()))
    }
}

fn built(name: &str) -> PathBuf {
    let mods = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods/built");
    mods.join(format!("{name}.slothmod"))
}

/// The runtime of the desktop and the one of Android.
fn both() -> [(TempDir, WasmModRuntime); 2] {
    both_with(|| Box::new(EmptyAssetLibrary))
}

fn both_with(library: fn() -> Box<dyn AssetLibrary + Send>) -> [(TempDir, WasmModRuntime); 2] {
    [WasmModRuntime::new, WasmModRuntime::interpreting].map(|make| {
        let folder = tempfile::tempdir().unwrap();
        let runtime = make(
            folder.path().join("mods"),
            Arc::new(move || Ok(library())),
            Arc::new(|| Box::new(Counting)),
        );
        (folder, runtime.unwrap())
    })
}

/// Installs and starts the built mod `name`, allowed what it wants.
fn start(runtime: &WasmModRuntime, name: &str) -> ModParts {
    let info = runtime.install(&built(name)).unwrap();
    runtime.start(&info.id, &info.capabilities).unwrap()
}

/// What a host keeps around commands and tools.
struct Harness {
    editor: SceneEditor,
    selection: Selection,
    camera: Camera,
    status: String,
}

impl Harness {
    fn new(size: f64) -> Self {
        let scene = new_scene_of(&mut Counting, Point::new(size, size));
        Self {
            editor: SceneEditor::new(scene),
            selection: Selection::default(),
            camera: Camera {
                center: Point::new(10.0, 10.0),
                zoom: 32.0,
            },
            status: String::new(),
        }
    }

    fn scene(&self) -> &Scene {
        self.editor.scene()
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut ToolContext) -> R) -> R {
        let target_layer = self.scene().layers.first().map(|l| l.id);
        let (mut door, mut sound, mut prefab) = (None, None, None);
        f(&mut ToolContext {
            editor: &mut self.editor,
            selection: &mut self.selection,
            camera: &mut self.camera,
            ids: &mut Counting,
            view_size: Point::new(640.0, 640.0),
            snap: SnapSettings {
                mode: SnapMode::Cells,
                objects: false,
                threshold: 0.0,
            },
            assets: &NoAssets,
            picked_asset: None,
            color: None,
            target_layer,
            finger: false,
            touch: false,
            status: &mut self.status,
            preview_door: &mut door,
            preview_sound: &mut sound,
            saved_prefab: &mut prefab,
        })
    }

    fn view<R>(&mut self, f: impl FnOnce(&ToolView) -> R) -> R {
        self.with(|cx| f(&cx.view()))
    }

    fn pointer(&mut self, tool: &mut dyn Tool, phase: PointerPhase, x: f64, y: f64) {
        let world = Point::new(x, y);
        let event = PointerEvent {
            phase,
            button: Button::Left,
            world,
            screen: self.camera.world_to_screen(world, Point::new(640.0, 640.0)),
            modifiers: Modifiers::default(),
            pressure: None,
            kind: PointerKind::Mouse,
        };
        self.with(|cx| tool.pointer(cx, &event));
    }

    fn run(&mut self, command: &mut dyn MapCommand) -> Result<String, ModError> {
        self.with(|cx| command.run(cx))
    }
}

#[test]
fn a_command_fills_the_map_in_one_step_to_undo() {
    for (_folder, runtime) in both() {
        let mut parts = start(&runtime, "dungeon-rooms");
        let command = parts.commands[0].as_mut();
        assert_eq!(command.id(), "mod:example.dungeon-rooms:make-rooms");
        assert_eq!(command.title(), "Make dungeon rooms");
        let mut h = Harness::new(20.0);
        let said = h.run(command).unwrap();
        assert!(
            said.starts_with("Made ") && said.ends_with(" rooms"),
            "{said}"
        );
        assert!(h.scene().walls.len() > 3 && !h.scene().doors.is_empty());
        h.editor.undo().unwrap();
        assert!(h.scene().walls.is_empty() && h.scene().doors.is_empty());
    }
}

#[test]
fn a_tool_draws_while_dragging_and_its_panel_changes_what_it_makes() {
    for (_folder, runtime) in both() {
        let mut parts = start(&runtime, "round-room");
        let tool = parts.tools[0].as_mut();
        let mut h = Harness::new(20.0);
        h.with(|cx| tool.activate(cx));
        let panel = h.view(|v| tool.panel(v));
        assert!(matches!(&panel.widgets[0], Widget::Number { value, .. } if *value == 24.0));
        for event in [
            PanelEvent::Slider {
                id: "corners".into(),
                value: 6.0,
            },
            PanelEvent::SliderDone {
                id: "corners".into(),
            },
        ] {
            h.with(|cx| tool.panel_event(cx, &event));
        }
        h.pointer(tool, PointerPhase::Press, 10.1, 9.9);
        h.pointer(tool, PointerPhase::Drag, 13.0, 10.1);
        assert!(tool.drafting());
        let shapes = h.view(|v| tool.overlay(v));
        assert!(matches!(&shapes[..], [Shape::Circle { radius, .. }] if *radius == 3.0));
        h.pointer(tool, PointerPhase::Release, 13.0, 10.1);
        assert!(!tool.drafting());
        assert_eq!(h.scene().walls[0].points.len(), 7, "six corners, closed");
        assert_eq!(h.status, "Round room drawn");
        h.editor.undo().unwrap();
        assert!(h.scene().walls.is_empty());
    }
}

/// Where one gets from `from`, through doors but not through walls, in steps of a quarter
/// cell.
fn reached(scene: &Scene, from: Point) -> HashSet<(i32, i32)> {
    let side = |a: Point, b: Point, p: Point| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
    let along = |s: &[Point], t: f64| {
        let part = |a: f64, b: f64| a + (b - a) * t;
        Point::new(part(s[0].x, s[1].x), part(s[0].y, s[1].y))
    };
    // What is left of the walls between the doors.
    let mut solid: Vec<[Point; 2]> = Vec::new();
    for wall in &scene.walls {
        for (n, s) in wall.points.windows(2).enumerate() {
            let in_it = |d: &&Door| d.wall == wall.id && d.segment == n;
            let mut spans: Vec<_> = (scene.doors.iter().filter(in_it)).map(|d| d.span).collect();
            spans.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut from = 0.0;
            for (start, end) in spans.into_iter().chain([(1.0, 1.0)]) {
                solid.push([along(s, from), along(s, start)]);
                from = end;
            }
        }
    }
    let blocked = |a: Point, b: Point| {
        solid.iter().any(|s| {
            side(a, b, s[0]) * side(a, b, s[1]) <= 0.0
                && side(s[0], s[1], a) * side(s[0], s[1], b) <= 0.0
                && s[0] != s[1]
        })
    };
    let at =
        |(x, y): (i32, i32)| Point::new(from.x + f64::from(x) * 0.25, from.y + f64::from(y) * 0.25);
    let mut open = vec![(0, 0)];
    let mut seen = HashSet::from([(0, 0)]);
    while let Some((x, y)) = open.pop() {
        for next in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
            let p = at(next);
            let on_map = p.x > 0.0 && p.y > 0.0 && p.x < scene.size.x && p.y < scene.size.y;
            if on_map && !seen.contains(&next) && !blocked(at((x, y)), p) {
                seen.insert(next);
                open.push(next);
            }
        }
    }
    seen
}

#[test]
fn the_cave_tool_digs_one_cave_into_the_area_and_another_in_its_place() {
    for (_folder, runtime) in both() {
        let mut parts = start(&runtime, "cave");
        let tool = parts.tools[0].as_mut();
        let mut h = Harness::new(40.0);
        h.with(|cx| tool.activate(cx));
        let floor = ContentHash::parse(&format!("sha256-{}", "a".repeat(64))).unwrap();
        h.with(|cx| tool.asset_picked(cx, &floor));
        h.pointer(tool, PointerPhase::Press, 35.0, 27.0);
        h.pointer(tool, PointerPhase::Drag, 5.0, 7.0);
        let shapes = h.view(|v| tool.overlay(v));
        assert_eq!(shapes.len(), 1, "the area, while dragging");
        h.pointer(tool, PointerPhase::Release, 5.0, 7.0);
        assert_eq!(h.status, "Cave dug; Dig again makes another one here");
        assert_eq!(h.scene().fills.len(), 1);
        let first = h.scene().walls.clone();
        let points: Vec<Point> = first.iter().flat_map(|w| w.points.clone()).collect();
        let inside = |p: &Point| (5.0..=35.0).contains(&p.x) && (7.0..=27.0).contains(&p.y);
        assert!(points.len() > 40 && points.iter().all(inside));

        // One way out: one wall ends at the area's edge twice, the others
        // are pillars, closed.
        let (open, closed): (Vec<_>, Vec<_>) =
            (first.iter()).partition(|w| w.points.first() != w.points.last());
        assert_eq!(open.len(), 1, "{} pillars", closed.len());
        let middles = (0..30).flat_map(|x| (0..20).map(move |y| (x, y)));
        let floors: Vec<Point> = middles
            .map(|(x, y)| Point::new(5.5 + f64::from(x), 7.5 + f64::from(y)))
            .filter(|&p| h.scene().fills[0].contains(p))
            .collect();
        assert!(floors.len() > 100, "{} cells", floors.len());
        let reached = reached(h.scene(), floors[0]);
        for p in &floors {
            let steps = |to: f64, from: f64| ((to - from) * 4.0).round() as i32;
            let step = (steps(p.x, floors[0].x), steps(p.y, floors[0].y));
            assert!(reached.contains(&step), "{p:?} is cut off");
        }

        let again = PanelEvent::Button { id: "again".into() };
        h.with(|cx| tool.panel_event(cx, &again));
        assert_eq!(h.scene().fills.len(), 1, "in place of the first");
        assert_ne!(h.scene().walls, first);
        h.editor.undo().unwrap();
        assert_eq!(h.scene().walls, first, "one step to undo");
        h.with(|cx| tool.panel_event(cx, &again));
        assert_eq!(h.scene().fills.len(), 1, "also after an undo");
    }
}

#[test]
fn the_dungeon_tool_joins_all_rooms_by_corridors_and_doors() {
    for (_folder, runtime) in both() {
        let mut parts = start(&runtime, "dungeon-rooms");
        let tool = parts.tools[0].as_mut();
        let mut h = Harness::new(44.0);
        h.with(|cx| tool.activate(cx));
        let floor = ContentHash::parse(&format!("sha256-{}", "a".repeat(64))).unwrap();
        h.with(|cx| tool.asset_picked(cx, &floor));
        h.pointer(tool, PointerPhase::Press, 2.0, 3.0);
        h.pointer(tool, PointerPhase::Drag, 42.0, 33.0);
        h.pointer(tool, PointerPhase::Release, 42.0, 33.0);
        assert!(h.status.starts_with("Built "), "{}", h.status);

        let scene = h.scene();
        let points = || scene.walls.iter().flat_map(|w| &w.points);
        let inside = |p: &Point| (2.0..=42.0).contains(&p.x) && (3.0..=33.0).contains(&p.y);
        assert!(points().all(inside));
        let secret = |d: &&Door| d.kind == DoorKind::Secret;
        assert_eq!(scene.doors.iter().filter(secret).count(), 1);

        // The floors of all rooms and corridors hang together.
        let cells = (0..40).flat_map(|x| (0..30).map(move |y| (x, y)));
        let floors: Vec<(i32, i32)> = cells
            .filter(|&(x, y)| {
                let p = Point::new(2.5 + f64::from(x), 3.5 + f64::from(y));
                scene.fills.iter().any(|f| f.contains(p))
            })
            .collect();
        let (x, y) = floors[floors.len() / 2];
        let reached = reached(scene, Point::new(2.5 + f64::from(x), 3.5 + f64::from(y)));
        let missed = |c: &&(i32, i32)| !reached.contains(&((c.0 - x) * 4, (c.1 - y) * 4));
        let missed: Vec<_> = floors.iter().filter(missed).collect();
        assert!(floors.len() > 200);
        // Where a corner is cut off, the wall runs through a cell's middle.
        let lone = |c: &&(i32, i32)| {
            let near = |o: &&&(i32, i32)| (o.0 - c.0).abs() + (o.1 - c.1).abs() == 1;
            missed.iter().filter(near).count() == 0
        };
        assert!(
            missed.iter().copied().all(|c| lone(&c)),
            "cut off: {missed:?}"
        );

        let (walls, doors) = (scene.walls.clone(), scene.doors.clone());
        let again = PanelEvent::Button { id: "again".into() };
        h.with(|cx| tool.panel_event(cx, &again));
        let kept = |w| h.scene().walls.contains(w);
        assert!(!walls.iter().any(kept), "in place of the first");
        h.editor.undo().unwrap();
        assert_eq!((&h.scene().walls, &h.scene().doors), (&walls, &doors));

        h.pointer(tool, PointerPhase::Press, 3.0, 3.0);
        h.pointer(tool, PointerPhase::Release, 9.0, 40.0);
        assert!(
            h.status.starts_with("Too small for a dungeon"),
            "{}",
            h.status
        );
    }
}

/// Assets by name, category and size in pixels.
const FURNITURE: [(&str, &str, u32, u32); 8] = [
    ("Old Sarcophagus", "objects", 256, 512),
    ("Iron Candelabra", "objects", 128, 128),
    ("Bedrock Pile", "objects", 256, 256),
    ("Oak Table Long", "objects", 768, 256),
    ("Wall Torch", "objects", 64, 128),
    ("Oak Crate", "objects", 256, 256),
    ("Flagstone Grey", "patterns", 512, 512),
    ("Stone Wall", "walls", 256, 64),
];

fn furniture_hash(n: usize) -> ContentHash {
    ContentHash::parse(&format!("sha256-{n:064x}")).unwrap()
}

/// A library of [`FURNITURE`], found by the beginnings of words.
struct Furniture;

impl Furniture {
    fn all() -> impl Iterator<Item = AssetSummary> {
        let all = FURNITURE.iter().enumerate();
        all.map(|(n, &(name, category, width, height))| AssetSummary {
            hash: furniture_hash(n),
            name: name.into(),
            category: category.into(),
            pack: "synthetic".into(),
            width,
            height,
            colorable: false,
            wall_mounted: false,
            tintable: false,
        })
    }
}

impl AssetLibrary for Furniture {
    fn import(&mut self, _: &Path, _: &mut Progress<'_>) -> Result<ImportReport, AssetError> {
        Err(AssetError::Io("nothing to import".into()))
    }
    fn packs(&self) -> Result<Vec<PackInfo>, AssetError> {
        Ok(Vec::new())
    }
    fn denies_third_party(&self, _: &Path) -> Result<Option<String>, AssetError> {
        Ok(None)
    }
    fn search(&self, query: &AssetQuery) -> Result<Vec<AssetSummary>, AssetError> {
        let matches = |a: &AssetSummary| {
            let name = a.name.to_lowercase();
            let begins = |word: &str| name.split(' ').any(|part| part.starts_with(word));
            query.category.as_ref().is_none_or(|c| *c == a.category)
                && query.text.split(' ').all(begins)
        };
        Ok(Self::all().filter(matches).take(query.limit).collect())
    }
    fn count(&self, query: &AssetQuery) -> Result<usize, AssetError> {
        Ok(self.search(query)?.len())
    }
    fn facets(&self, _: &AssetQuery) -> Result<AssetFacets, AssetError> {
        Ok(AssetFacets::default())
    }
    fn asset(&self, hash: &ContentHash) -> Result<Option<AssetSummary>, AssetError> {
        Ok(Self::all().find(|a| a.hash == *hash))
    }
    fn find(&self, _: &str, _: &str) -> Result<Option<ContentHash>, AssetError> {
        Ok(None)
    }
    fn read(&self, _: &ContentHash) -> Result<Vec<u8>, AssetError> {
        Err(AssetError::Io("no images here".into()))
    }
    fn locations(&self, _: &ContentHash) -> Result<Vec<AssetLocation>, AssetError> {
        Ok(Vec::new())
    }
}

/// The dungeon tool building a `theme` (its place in the menu) on the whole
/// of a map of `size`.
fn themed(tool: &mut dyn Tool, theme: usize, size: f64) -> Harness {
    let mut h = Harness::new(size);
    h.with(|cx| tool.activate(cx));
    let id = "theme".into();
    h.with(|cx| tool.panel_event(cx, &PanelEvent::Menu { id, index: theme }));
    let whole = PanelEvent::Button { id: "whole".into() };
    h.with(|cx| tool.panel_event(cx, &whole));
    assert!(h.status.starts_with("Built "), "{}", h.status);
    h
}

#[test]
fn a_crypt_is_furnished_and_lit_from_the_library() {
    for (_folder, runtime) in both_with(|| Box::new(Furniture)) {
        let mut parts = start(&runtime, "dungeon-rooms");
        let tool = parts.tools[0].as_mut();
        let mut h = themed(tool, 1, 40.0);
        let nothing_for = "your library has nothing for: ";
        assert!(h.status.contains(nothing_for), "{}", h.status);
        assert!(!h.status.contains("sarcophagus"), "{}", h.status);

        let scene = h.scene();
        let objects = || scene.objects.iter();
        let of = |n: usize| objects().filter(move |o| o.asset == furniture_hash(n));
        assert!(of(0).count() > 0, "sarcophagi");
        assert_eq!(of(1).count(), scene.lights.len(), "a candelabra per light");
        assert!(!scene.lights.is_empty());
        let on_floor = |p: Point| scene.fills.iter().any(|f| f.contains(p));
        assert!(objects().all(|o| on_floor(o.transform.position)));
        let stone = Some(furniture_hash(7));
        assert!(scene.walls.iter().all(|w| w.style == stone));

        let before = (scene.lights.clone(), scene.objects.clone());
        let again = PanelEvent::Button { id: "again".into() };
        h.with(|cx| tool.panel_event(cx, &again));
        let kept = |l| h.scene().lights.contains(l);
        assert!(!before.0.iter().any(kept), "in place of the first");
        h.editor.undo().unwrap();
        assert_eq!(h.scene().lights, before.0);
        assert_eq!(h.scene().objects, before.1, "one step to undo");
    }
}

#[test]
fn a_prison_has_cells_and_no_furniture_but_what_its_name_says() {
    for (_folder, runtime) in both_with(|| Box::new(Furniture)) {
        let mut parts = start(&runtime, "dungeon-rooms");
        let h = themed(parts.tools[0].as_mut(), 2, 100.0);
        let bars = |d: &&Door| d.kind == DoorKind::Portcullis;
        assert!(h.scene().doors.iter().filter(bars).count() > 6);
        let objects = || h.scene().objects.iter();
        let bedrock = furniture_hash(2);
        assert!(objects().all(|o| o.asset != bedrock), "bedrock is no bed");
        assert!(objects().count() > 20);
    }
}

#[test]
fn notes_tell_the_gm_what_each_room_is_for() {
    for (_folder, runtime) in both() {
        let mut parts = start(&runtime, "dungeon-rooms");
        let tool = parts.tools[0].as_mut();
        let mut h = themed(tool, 2, 44.0);
        let notes = h.scene().notes.clone();
        let titled = |title: &str| notes.iter().filter(|n| n.title == title).count();
        assert_eq!(titled("Guard room"), 1);
        assert_eq!(titled("Smuggler's store"), 1, "the secret room");
        assert!(titled("Cell block") > 0);
        let rooms = h.status.split(' ').nth(1).unwrap();
        assert_eq!(notes.len().to_string(), rooms, "one per room");
        assert!(notes.iter().all(|n| !n.gm_notes.is_empty()));
        assert!(notes.iter().all(|n| n.read_aloud.is_empty()));
        // Numbered as one reads.
        let row = |i: usize| (notes[i].position.y / 8.0).floor();
        assert!((1..notes.len()).all(|i| row(i - 1) <= row(i)));
        let keys: Vec<String> = (1..=notes.len()).map(|n| n.to_string()).collect();
        assert!(notes.iter().map(|n| &n.key).eq(&keys));

        let again = PanelEvent::Button { id: "again".into() };
        h.with(|cx| tool.panel_event(cx, &again));
        let ids = |notes: &[Note]| notes.iter().map(|n| n.id).collect::<HashSet<_>>();
        assert!(ids(&h.scene().notes).is_disjoint(&ids(&notes)));
        assert_eq!(h.scene().notes[0].key, "1", "the old ones are gone");

        let id = "notes".into();
        h.with(|cx| tool.panel_event(cx, &PanelEvent::Menu { id, index: 1 }));
        h.with(|cx| tool.panel_event(cx, &again));
        assert!(h.scene().notes.is_empty());
        assert!(!h.scene().walls.is_empty());
    }
}

#[test]
fn a_temple_has_a_pool_that_goes_with_the_next_build() {
    for (_folder, runtime) in both_with(|| Box::new(Furniture)) {
        let mut parts = start(&runtime, "dungeon-rooms");
        let tool = parts.tools[0].as_mut();
        let mut h = themed(tool, 5, 44.0);
        let pools = h.scene().fluids.clone();
        assert!(!pools.is_empty());
        for pool in &pools {
            assert_eq!(pool.kind, FluidKind::Water);
            let on_floor = |p: &Point| h.scene().fills.iter().any(|f| f.contains(*p));
            assert!(pool.polygon.iter().all(on_floor), "inside its room");
            let in_water = |o: &PlacedObject| pool.contains(o.transform.position);
            assert!(!h.scene().objects.iter().any(in_water), "nothing in it");
        }
        assert!(h.scene().notes.iter().any(|n| n.title == "Cleansing pool"));

        let again = PanelEvent::Button { id: "again".into() };
        h.with(|cx| tool.panel_event(cx, &again));
        let old = |f: &Fluid| pools.iter().any(|p| p.id == f.id);
        assert!(!h.scene().fluids.iter().any(old), "in place of the first");
    }
}

#[test]
fn without_a_library_a_mine_is_built_and_lit_all_the_same() {
    for (_folder, runtime) in both() {
        let mut parts = start(&runtime, "dungeon-rooms");
        let h = themed(parts.tools[0].as_mut(), 3, 40.0);
        assert!(!h.scene().walls.is_empty() && !h.scene().lights.is_empty());
        assert!(h.scene().objects.is_empty());
        assert!(h.status.contains(" more"), "{}", h.status);
    }
}

#[test]
fn a_cave_needs_room_and_fills_a_large_map_in_time() {
    for (_folder, runtime) in both() {
        let mut parts = start(&runtime, "cave");
        let tool = parts.tools[0].as_mut();
        let mut h = Harness::new(100.0);
        h.with(|cx| tool.activate(cx));
        h.pointer(tool, PointerPhase::Press, 3.0, 3.0);
        h.pointer(tool, PointerPhase::Release, 6.0, 12.0);
        assert!(h.status.starts_with("Too small for a cave"), "{}", h.status);
        assert!(h.scene().walls.is_empty());
        let whole = PanelEvent::Button { id: "whole".into() };
        h.with(|cx| tool.panel_event(cx, &whole));
        assert_eq!(h.status, "Cave dug; Dig again makes another one here");
        let first = h.scene().walls.clone();
        assert!(!first.is_empty());
        h.with(|cx| tool.panel_event(cx, &whole));
        let kept = |w| h.scene().walls.contains(w);
        assert!(!first.iter().any(kept), "another cave, not one on top");
    }
}

const TEXT: &str = "#######\n#..#..#\n#..+..#\n#..#..#\n#######\n";

#[test]
fn a_map_format_opens_and_is_written_the_same() {
    for (folder, runtime) in both() {
        let parts = start(&runtime, "text-map");
        let file = folder.path().join("two rooms.txt");
        fs::write(&file, TEXT).unwrap();
        let imported = parts.importers[0]
            .import(&file, &mut Counting, &EmptyAssetLibrary)
            .unwrap();
        let scene = imported.scene;
        assert_eq!(scene.name, "two rooms");
        assert_eq!(scene.size, Point::new(7.0, 5.0));
        assert_eq!(scene.doors.len(), 1);
        let info = runtime.installed().remove(0);
        assert_eq!(runtime.log(&info.id), ["Read two rooms: 7 × 5, 12 walls"]);

        let options = BakeOptions {
            pixels_per_cell: 16,
        };
        let baked = bake_levels(&scene, &NoAssets, &NoImages, options, &mut |_, _| Ok(())).unwrap();
        let out = folder.path().join("out.txt");
        let exporter = &parts.exporters[0];
        assert_eq!(exporter.files(&scene, &out), slice::from_ref(&out));
        exporter.export(&scene, &baked, &out).unwrap();
        assert_eq!(fs::read_to_string(&out).unwrap(), TEXT);

        fs::write(&file, [0xff, 0xfe]).unwrap();
        let refused = parts.importers[0].import(&file, &mut Counting, &EmptyAssetLibrary);
        assert!(refused.unwrap_err().to_string().contains("UTF-8"));
    }
}

#[test]
fn what_a_failing_or_crashing_mod_changed_is_taken_back_and_it_can_run_again() {
    for (_folder, runtime) in both() {
        let mut parts = start(&runtime, "misbehaving");
        let mut h = Harness::new(20.0);
        for (i, says) in [(0, "changed my mind"), (1, "crashed"), (2, "crashed")] {
            let e = h.run(parts.commands[i].as_mut()).unwrap_err();
            assert!(matches!(&e, ModError::Failed(_)), "{e}");
            assert!(e.to_string().contains(says), "{e}");
            assert!(h.scene().lights.is_empty(), "command {i}");
        }
        let said = h.run(parts.commands[3].as_mut()).unwrap();
        assert_eq!(said, "all refused");
        assert_eq!(h.scene().lights.len(), 1);
        let log = runtime.log("example.misbehaving").join("\n");
        assert!(log.contains("running crash"), "{log}");
    }
}

#[test]
fn a_tool_that_hangs_is_stopped() {
    for (_folder, runtime) in both() {
        let mut parts = start(&runtime, "misbehaving");
        let mut h = Harness::new(20.0);
        let tool = parts.tools[0].as_mut();
        h.pointer(tool, PointerPhase::Press, 3.0, 3.0);
        assert!(h.status.starts_with("Hang: the mod failed"), "{}", h.status);
        assert!(h.scene().lights.is_empty());
    }
}

#[test]
fn an_export_writes_only_the_files_it_announced() {
    let [(folder, runtime), _] = both();
    let parts = start(&runtime, "misbehaving");
    let scene = new_scene_of(&mut Counting, Point::new(4.0, 4.0));
    let out = folder.path().join("map.bin");
    let exporter = &parts.exporters[0];
    assert_eq!(exporter.files(&scene, &out).len(), 2);
    let e = exporter.export(&scene, &[], &out).unwrap_err();
    assert!(e.to_string().contains("didn't announce"), "{e}");
    assert!(!out.exists(), "nothing is written then");
}

/// The built mod `name` with `change` made to its file `entry`.
fn changed(
    folder: &Path,
    name: &str,
    entry: &str,
    change: impl FnOnce(Vec<u8>) -> Vec<u8>,
) -> PathBuf {
    let mut zip = ZipArchive::new(fs::File::open(built(name)).unwrap()).unwrap();
    let mut read = |name: &str| {
        let mut bytes = Vec::new();
        zip.by_name(name).unwrap().read_to_end(&mut bytes).unwrap();
        bytes
    };
    let mut files = ["mod.json", "mod.wasm"].map(|name| (name, read(name)));
    let file = files.iter_mut().find(|f| f.0 == entry).unwrap();
    file.1 = change(mem::take(&mut file.1));
    let path = folder.join("changed.slothmod");
    let mut out = ZipWriter::new(fs::File::create(&path).unwrap());
    for (name, bytes) in files {
        out.start_file(name, SimpleFileOptions::default()).unwrap();
        out.write_all(&bytes).unwrap();
    }
    out.finish().unwrap();
    path
}

/// The built mod `name` with another `mod.json`.
fn with_manifest(folder: &Path, name: &str, change: impl FnOnce(String) -> String) -> PathBuf {
    changed(folder, name, "mod.json", |bytes| {
        change(String::from_utf8(bytes).unwrap()).into_bytes()
    })
}

/// `bytes` with each `from` replaced by `to`, which is as long.
fn replaced(mut bytes: Vec<u8>, from: &str, to: &str) -> Vec<u8> {
    assert_eq!(from.len(), to.len());
    let found: Vec<usize> = (0..bytes.len() - from.len())
        .filter(|i| bytes[*i..].starts_with(from.as_bytes()))
        .collect();
    assert!(!found.is_empty(), "{from} isn't in there");
    for at in found {
        bytes[at..at + to.len()].copy_from_slice(to.as_bytes());
    }
    bytes
}

#[test]
fn a_mod_makes_water_ground_and_a_portal_in_one_step_to_undo() {
    for (_folder, runtime) in both() {
        let mut parts = start(&runtime, "landscape");
        let mut h = Harness::new(24.0);
        let before = h.scene().clone();
        h.run(parts.commands[0].as_mut()).unwrap();
        let scene = h.scene();
        let middle = Point::new(12.0, 12.0);
        let [pond] = &scene.fluids[..] else {
            panic!("{} ponds", scene.fluids.len());
        };
        assert_eq!((&pond.kind, pond.layer), (&FluidKind::Water, None));
        assert!(!pond.contains(middle), "the island is dry");
        assert!(pond.contains(Point::new(17.0, 12.0)));
        let ground = scene.surface(Surface::Ground).unwrap();
        let cover = |x, y| weights_at(ground, Point::new(x, y));
        assert_eq!(cover(1.0, 1.0), [1.0, 0.0], "grass alone");
        assert!(cover(1.0, 12.0)[1] > 0.5, "the trail");
        let [ferry] = &scene.portals[..] else {
            panic!("{} portals", scene.portals.len());
        };
        assert_eq!(ferry.levels, [scene.level.id]);
        assert!(matches!(&ferry.target, Target::Here(a)
            if a.level.is_none() && a.rect.contains(middle)));
        h.editor.undo().unwrap();
        assert_eq!(*h.scene(), before);
    }
}

#[test]
fn a_mod_made_for_an_older_interface_runs() {
    let old = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/round-room-1.0.slothmod");
    for (_folder, runtime) in both() {
        let info = runtime.install(&old).unwrap();
        let mut parts = runtime.start(&info.id, &info.capabilities).unwrap();
        let mut h = Harness::new(20.0);
        let tool = parts.tools[0].as_mut();
        h.with(|cx| tool.activate(cx));
        h.pointer(tool, PointerPhase::Press, 10.0, 10.0);
        h.pointer(tool, PointerPhase::Drag, 13.0, 10.0);
        h.pointer(tool, PointerPhase::Release, 13.0, 10.0);
        assert_eq!(h.scene().walls.len(), 1);
    }
}

#[test]
fn a_mod_made_for_a_newer_interface_runs_if_it_can_and_else_says_so() {
    let [(folder, runtime), _] = both();
    let newer = |code| replaced(code, "@1.1.0", "@1.9.0");
    let path = changed(folder.path(), "landscape", "mod.wasm", newer);
    let info = runtime.install(&path).unwrap();
    runtime.start(&info.id, &info.capabilities).unwrap();
    let path = changed(folder.path(), "landscape", "mod.wasm", |code| {
        replaced(newer(code), "add-liquid", "add-clouds")
    });
    let why = runtime.install(&path).unwrap_err().to_string();
    assert!(why.contains("newer version of MapSloth"), "{why}");
}

#[test]
fn a_mod_gets_only_what_it_asks_for_and_was_allowed() {
    let [(folder, runtime), _] = both();
    let quiet = with_manifest(folder.path(), "dungeon-rooms", |m| {
        m.replace("\"read-map\", \"edit-map\"", "\"read-map\"")
    });
    let e = runtime.install(&quiet).unwrap_err();
    assert!(e.to_string().contains("without asking for it"), "{e}");
    assert!(runtime.installed().is_empty());

    runtime.install(&built("dungeon-rooms")).unwrap();
    let refused = runtime.start("example.dungeon-rooms", &[Capability::ReadMap]);
    assert!(matches!(refused, Err(ModError::Invalid(_))));
}

#[test]
fn a_mod_put_into_the_folder_by_hand_counts_as_installed() {
    let [(_, runtime), _] = both();
    assert!(runtime.installed().is_empty());
    let kept = runtime.folder().join("example.round-room.slothmod");
    fs::copy(
        built("round-room"),
        runtime.folder().join("my mod.slothmod"),
    )
    .unwrap();
    assert_eq!(runtime.installed().len(), 1);
    assert!(kept.exists(), "it has its own name now");

    // A second file of the same mod changes nothing.
    fs::copy(built("round-room"), runtime.folder().join("copy.slothmod")).unwrap();
    assert_eq!(runtime.installed().len(), 1);
    runtime
        .start("example.round-room", &Capability::ALL)
        .unwrap();
}

#[test]
fn files_that_are_no_mods_are_refused_and_mods_are_removed() {
    let [(folder, runtime), _] = both();
    let odd = [(
        "api",
        with_manifest(folder.path(), "round-room", |m| {
            m.replace("\"api\": 1", "\"api\": 2")
        }),
    )];
    for (what, path) in odd {
        assert!(runtime.inspect(&path).is_err(), "{what}");
    }
    let outside = with_manifest(folder.path(), "round-room", |m| {
        m.replace("example.round-room", "../evil")
    });
    assert!(runtime.install(&outside).is_err());
    let text = folder.path().join("text.slothmod");
    fs::write(&text, "hello").unwrap();
    assert!(runtime.inspect(&text).is_err());

    let info = runtime.install(&built("round-room")).unwrap();
    assert_eq!(runtime.installed(), [info]);
    runtime.remove("example.round-room").unwrap();
    assert!(runtime.installed().is_empty());
    assert!(runtime.remove("../text").is_err());
}
