//! Window tests (ADR-0087): the real window and its callbacks on Slint's
//! testing backend, with in-memory ports and a fake VTT. No display, no
//! OpenGL: the map isn't drawn.
//!
//! Slint's context is per thread, but the event loop it hands work to
//! (`upgrade_in_event_loop`) can be set up only once per process. So every
//! window test runs on one thread that owns the testing backend
//! ([`on_ui_thread`]); the tests themselves stay separate.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        mpsc::{self, Sender},
    },
    thread,
};

use i_slint_backend_testing::ElementHandle;
use mapsloth_application::{
    bake::{LevelBake, SeparateArt},
    ports::{
        AssetError, AssetFacets, AssetImages, AssetLibrary, AssetLocation, AssetQuery,
        AssetSummary, DecodedImage, ImportReport, PackInfo, SequentialIdGenerator, Viewport,
        ViewportError, ViewportFrame,
    },
    print::{bake::PageImages, model::Page},
    secrets::MemorySecretStore,
    settings::{Settings, SettingsError, SettingsStore},
    testing::{MemoryPrefabStore, MemoryRecoveryStore, MemorySceneRepository},
};
use mapsloth_domain::scene::{ContentHash, Scene};
use mapsloth_plugin_api::{
    Connection, Destination, ExportError, Exporter, LinkError, PrintWriter, SceneState, Sent,
    VttFolder, VttLink, VttStructure, World,
};
use slint::{
    Model,
    platform::update_timers_and_animations,
    private_unstable_api::re_exports::{ItemTreeRc, Orientation, WindowInner},
};

use super::*;
use crate::generated::PrintState;

type Job = Box<dyn FnOnce() + Send>;
/// A test's body and where its outcome goes.
type Queued = (Job, Sender<thread::Result<()>>);

/// Runs `test` on the window test thread and waits for it; its panic
/// (a failed assertion) fails the calling test.
fn on_ui_thread(test: impl FnOnce() + Send + 'static) {
    static JOBS: OnceLock<Mutex<Sender<Queued>>> = OnceLock::new();
    let jobs = JOBS.get_or_init(|| {
        let (send, receive) = mpsc::channel::<Queued>();
        thread::Builder::new()
            .name("window-tests".into())
            .spawn(move || {
                // With an event loop: deferred work runs in `settle`.
                i_slint_backend_testing::init_integration_test_with_mock_time();
                for (job, done) in receive {
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
                    let _ = done.send(result);
                }
            })
            .expect("the window test thread starts");
        Mutex::new(send)
    });
    let (done, result) = mpsc::channel();
    jobs.lock()
        .expect("no window test broke the queue")
        .send((Box::new(test), done))
        .expect("the window test thread runs");
    if let Err(panic) = result.recv().expect("the window test thread answers") {
        std::panic::resume_unwind(panic);
    }
}

/// Runs what was handed to the event loop (e.g. a dialog opened later)
/// and the `changed` handlers, as a real event loop turn does before it
/// draws.
fn settle() {
    slint::quit_event_loop().expect("the testing backend has an event loop");
    slint::run_event_loop().expect("the queued work runs");
    update_timers_and_animations();
}

/// [`settle`], then builds what `if`s and `for`s show, as drawing does:
/// layouts only count those once built.
fn settle_drawn(app: &App) {
    settle();
    WindowInner::from_pub(app.ui.window()).ensure_tree_instantiated();
}

/// The window with in-memory ports, one fake VTT and no map file.
fn window() -> App {
    build(services(), None).expect("the window builds")
}

fn services() -> Services {
    Services {
        repository: Box::new(MemorySceneRepository::default()),
        ids: Box::new(SequentialIdGenerator::default()),
        viewport: Box::new(NoViewport),
        library: Box::new(EmptyLibrary),
        images: Arc::new(NoImages),
        open_library: Arc::new(|| Ok(Box::new(EmptyLibrary) as Box<dyn AssetLibrary + Send>)),
        exporters: vec![Arc::new(NoExporter)],
        recovery: Box::new(MemoryRecoveryStore::default()),
        settings: Box::new(NoSettings),
        importers: Vec::new(),
        tools: Vec::new(),
        prefabs: Box::new(MemoryPrefabStore::default()),
        services: Vec::new(),
        themes_dir: None,
        links: vec![Arc::new(FakeVtt)],
        secrets: Some(Arc::new(MemorySecretStore::default())),
        printer: Arc::new(NoPrintWriter),
    }
}

/// Whether the window shows an element labelled `label` (dialogs
/// included).
fn shows(app: &App, label: &str) -> bool {
    ElementHandle::find_by_accessible_label(&app.ui, label)
        .next()
        .is_some()
}

#[test]
fn update_in_the_vtt_without_a_connection_opens_vtt_connections() {
    on_ui_thread(|| {
        let app = window();
        assert!(!shows(&app, "VTT connections"));
        // Once a crash: the dialog's handler borrowed the state this one held.
        app.ui.invoke_vtt_quick_send();
        settle();
        assert!(shows(&app, "VTT connections"), "the dialog is open");
        assert_eq!(app.ui.get_conn_note(), "No connection yet: add one.");
    });
}

#[test]
fn update_in_the_vtt_without_a_world_picked_opens_the_export_dialog() {
    on_ui_thread(|| {
        let app = window();
        app.ui.invoke_conn_add();
        app.ui.set_export_target(0);
        app.ui.invoke_vtt_quick_send();
        settle();
        assert_eq!(app.ui.get_export_target(), 1, "sending to the connection");
        assert!(shows(&app, "Export map"), "the export dialog is open");
    });
}

#[test]
fn a_renamed_connection_shows_its_new_name_in_the_menu() {
    on_ui_thread(|| {
        let app = window();
        app.ui.invoke_conn_add();
        assert_eq!(names(&app), ["Fake VTT"]);
        app.ui.set_conn_name("Home server".into());
        app.ui.invoke_conn_apply();
        assert_eq!(names(&app), ["Home server"], "right away, not on reopening");
    });
}

#[test]
fn check_connection_says_what_to_enter_first() {
    on_ui_thread(|| {
        let app = window();
        app.ui.invoke_conn_add();
        app.ui.invoke_conn_check();
        assert!(
            app.ui
                .get_conn_note()
                .starts_with("Enter the relay's address first"),
            "{}",
            app.ui.get_conn_note()
        );
        app.ui.set_conn_url("http://relay:3010".into());
        app.ui.invoke_conn_check();
        assert_eq!(app.ui.get_conn_note(), "Enter the relay's API key first");
        app.ui.set_conn_key("secret".into());
        app.ui.invoke_conn_check();
        settle_until(|| !app.ui.get_conn_busy());
        assert!(
            app.ui.get_conn_note().starts_with("Connected. 1 world"),
            "{}",
            app.ui.get_conn_note()
        );
    });
}

/// Folding a dock section must not cap the window's height: a column of
/// fixed-height rows once passed its maximum on to the window (560 px with
/// *Levels and layers* folded), and a maximized window drew only that much.
/// (The testing backend doesn't apply the window's limits, so the test asks
/// the layout for them, as the real backend does.)
#[test]
fn folding_a_dock_section_leaves_the_window_free_to_grow() {
    on_ui_thread(|| {
        let app = window();
        app.ui.show().expect("the window shows");
        // Wide enough for both docks.
        app.ui
            .window()
            .set_size(slint::LogicalSize::new(1600.0, 900.0));
        settle_drawn(&app);
        for (map_open, tool_panel_open, right_folded, bottom_folded) in [
            (true, true, false, false),
            (false, true, false, false),
            (false, false, false, false),
            (true, false, false, false),
            (false, true, true, false),
            (false, true, false, true),
            (true, false, true, true),
            (false, false, true, true),
        ] {
            app.ui.set_map_open(map_open);
            app.ui.set_tool_panel_open(tool_panel_open);
            app.ui.set_right_folded(right_folded);
            app.ui.set_bottom_folded(bottom_folded);
            settle_drawn(&app);
            let (min, max) = limits(&app, Orientation::Vertical);
            assert!(
                max >= 10_000.0 && min <= 560.0,
                "height {min}..{max} with levels and layers open {map_open}, tool panel \
                 open {tool_panel_open}, right dock folded {right_folded}, library folded \
                 {bottom_folded}"
            );
            let (min, max) = limits(&app, Orientation::Horizontal);
            assert!(max >= 10_000.0 && min <= 800.0, "width {min}..{max}");
        }
    });
}

/// The docks' controls stay inside the window next to a wide tool dock
/// and library: at 1280 px the map dock's were cut off at the window's
/// edge, and narrower windows pushed it out further. It folds to its
/// strip when there is no room for it.
#[test]
fn the_docks_controls_stay_inside_a_narrow_window() {
    on_ui_thread(|| {
        let app = window();
        app.ui.show().expect("the window shows");
        app.ui.set_left_dock_width(347.0);
        app.ui.set_right_dock_width(240.0);
        // A wide library header, as with a large library and a tool that
        // takes assets.
        app.ui.set_library_tool_category("Objects".into());
        app.ui.set_asset_count("133466 assets".into());
        for width in [1280.0, 1100.0, 1000.0] {
            app.ui
                .window()
                .set_size(slint::LogicalSize::new(width, 800.0));
            settle_drawn(&app);
            settle_drawn(&app);
            let shown = !app.ui.get_right_squeezed();
            if width >= 1280.0 {
                assert!(shown, "the map dock fits at {width} px");
                for label in ["Remove level", "Remove layer", "Move selection here"] {
                    assert!(shows(&app, label), "{label}");
                }
            }
            for kind in ["Button", "ComboBox", "Slider", "CheckBox", "LineEdit"] {
                for element in ElementHandle::find_by_element_type_name(&app.ui, kind) {
                    let right = element.absolute_position().x + element.size().width;
                    assert!(
                        right <= width + 0.5,
                        "{kind} {:?} ends at {right} of {width} (map dock shown: {shown})",
                        element.accessible_label()
                    );
                }
            }
        }
    });
}

/// The window's smallest and largest size along `side`, as the real
/// backend passes them on to the window manager.
fn limits(app: &App, side: Orientation) -> (f32, f32) {
    let component = WindowInner::from_pub(app.ui.window()).component();
    let info = ItemTreeRc::borrow_pin(&component)
        .as_ref()
        .layout_info(side);
    (info.min, info.max)
}

#[test]
fn a_layer_is_set_to_send_its_objects_as_tiles() {
    on_ui_thread(|| {
        let app = window();
        let rows = || {
            use slint::Model;
            app.ui
                .get_layer_rows()
                .iter()
                .map(|r| (r.name.to_string(), r.tiles.to_string(), r.id.to_string()))
                .collect::<Vec<_>>()
        };
        let gm = rows()
            .into_iter()
            .find(|r| r.0 == "GM")
            .expect("a new map has a GM layer");
        assert_eq!(gm.1, "hidden tiles", "GM layers by default");
        app.ui.invoke_layer_targeted(gm.2.into());
        assert!(app.ui.get_layer_tiles() && app.ui.get_layer_tiles_hidden());
        let objects = rows().into_iter().find(|r| r.0 == "Objects").unwrap();
        assert_eq!(objects.1, "");
        app.ui.invoke_layer_targeted(objects.2.into());
        assert!(!app.ui.get_layer_tiles() && app.ui.get_layer_tiles_possible());
        app.ui.invoke_layer_tiles_toggled(true);
        let objects = rows().into_iter().find(|r| r.0 == "Objects").unwrap();
        assert_eq!(objects.1, "tiles");
        assert!(app.ui.get_layer_tiles());
        app.ui.invoke_undo();
        assert_eq!(
            rows().into_iter().find(|r| r.0 == "Objects").unwrap().1,
            "",
            "undone"
        );
        let overhead = rows().into_iter().find(|r| r.0 == "Overhead").unwrap();
        app.ui.invoke_layer_targeted(overhead.2.into());
        assert!(
            !app.ui.get_layer_tiles_possible(),
            "Overhead stays in the image"
        );
    });
}

#[test]
fn the_place_tool_s_picked_asset_shows_where_it_is_stored() {
    on_ui_thread(|| {
        let app = window();
        assert_eq!(app.ui.get_inspector_places().row_count(), 0);
        app.ui
            .invoke_pick_asset(format!("sha256-{}", "a".repeat(64)).into());
        settle();
        assert_eq!(app.ui.get_tool().as_str(), "mapsloth.place");
        let files: Vec<String> = app
            .ui
            .get_inspector_places()
            .iter()
            .map(|p| p.file.to_string())
            .collect();
        assert_eq!(files, vec!["/nowhere/test.dungeondraft_pack".to_string()]);
        assert!(
            app.ui
                .get_inspector_places_title()
                .starts_with("Picked asset"),
            "{}",
            app.ui.get_inspector_places_title()
        );
        // Another tool: the picked asset isn't the inspector's any more.
        app.ui.set_tool("mapsloth.select".into());
        app.ui.invoke_tool_changed();
        settle();
        assert_eq!(app.ui.get_inspector_places().row_count(), 0);
    });
}

#[test]
fn a_right_clicked_asset_shows_where_it_is_stored() {
    on_ui_thread(|| {
        let app = window();
        app.ui
            .invoke_locate_asset(format!("sha256-{}", "a".repeat(64)).into());
        assert!(app.ui.get_located_shown(), "the card opens");
        let places: Vec<(String, String, String)> = {
            use slint::Model;
            app.ui
                .get_located_places()
                .iter()
                .map(|p| (p.pack.to_string(), p.file.to_string(), p.inside.to_string()))
                .collect()
        };
        assert_eq!(
            places,
            vec![(
                "Test Pack".to_string(),
                "/nowhere/test.dungeondraft_pack".to_string(),
                "textures/objects/Barrel.png".to_string()
            )]
        );
        // A file that isn't there any more is said so, not opened.
        app.ui
            .invoke_reveal_file("/nowhere/test.dungeondraft_pack".into());
        assert!(
            app.ui
                .get_status()
                .starts_with("Could not open the file manager"),
            "{}",
            app.ui.get_status()
        );
    });
}

fn names(app: &App) -> Vec<String> {
    use slint::Model;
    app.ui
        .get_conn_names()
        .iter()
        .map(|n| n.to_string())
        .collect()
}

/// Runs the event loop's work until `done` (work from other threads, such
/// as a connection check, arrives a moment later).
/// The print panel's summary lines.
fn print_summary(app: &App) -> Vec<String> {
    let p = app.ui.global::<PrintState>();
    (0..p.get_summary().row_count())
        .filter_map(|i| p.get_summary().row_data(i))
        .map(|s| s.to_string())
        .collect()
}

#[test]
fn print_mode_lays_out_the_map_and_follows_its_settings() {
    on_ui_thread(|| {
        let app = window();
        let p = app.ui.global::<PrintState>();
        p.invoke_enter();
        settle();
        assert!(p.get_active());
        // The level being edited goes on the front.
        let levels = p.get_levels();
        assert_eq!(levels.row_count(), 1);
        assert_eq!(levels.row_data(0).unwrap().role, 1);
        settle_until(|| !print_summary(&app).is_empty() || !p.get_error().is_empty());
        assert_eq!(p.get_error(), "");
        let first = print_summary(&app);
        assert!(first[0].contains("poster"), "{first:?}");
        assert!(p.get_sheets().row_count() > 0, "the sheets are previewed");
        assert!(p.get_assembled().row_count() > 0, "the joined poster too");
        // Larger pieces: fewer pages.
        p.set_piece(1);
        p.invoke_changed();
        settle_until(|| print_summary(&app) != first);
        assert_ne!(print_summary(&app), first);
        p.invoke_leave();
        settle();
        assert!(!p.get_active());
    });
}

fn settle_until(done: impl Fn() -> bool) {
    for _ in 0..200 {
        settle();
        if done() {
            return;
        }
        thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the background work didn't finish");
}

struct NoViewport;

impl Viewport for NoViewport {
    fn init(
        &mut self,
        _: &dyn Fn(&std::ffi::CStr) -> *const std::ffi::c_void,
    ) -> Result<(), ViewportError> {
        Ok(())
    }
    fn render(&mut self, _: &ViewportFrame) -> bool {
        false
    }
    fn release(&mut self) {}
}

struct EmptyLibrary;

impl AssetLibrary for EmptyLibrary {
    fn import(
        &mut self,
        _: &Path,
        _: &mut dyn FnMut(usize, usize),
    ) -> Result<ImportReport, AssetError> {
        Err(AssetError::Io("no imports in window tests".into()))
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
    fn asset(&self, _: &ContentHash) -> Result<Option<AssetSummary>, AssetError> {
        Ok(None)
    }
    fn find(&self, _: &str, _: &str) -> Result<Option<ContentHash>, AssetError> {
        Ok(None)
    }
    fn read(&self, _: &ContentHash) -> Result<Vec<u8>, AssetError> {
        Err(AssetError::Io("no assets in window tests".into()))
    }
    /// Every asset is in one pack file, which doesn't exist.
    fn locations(&self, _: &ContentHash) -> Result<Vec<AssetLocation>, AssetError> {
        Ok(vec![AssetLocation {
            pack: "test".into(),
            pack_name: "Test Pack".into(),
            file: PathBuf::from("/nowhere/test.dungeondraft_pack"),
            inside: Some("textures/objects/Barrel.png".into()),
        }])
    }
}

struct NoImages;

impl AssetImages for NoImages {
    fn decode(&self, _: &ContentHash, _: u32) -> Result<DecodedImage, AssetError> {
        Err(AssetError::Io("no assets in window tests".into()))
    }
}

struct NoSettings;

impl SettingsStore for NoSettings {
    fn load(&self) -> Result<Settings, SettingsError> {
        Ok(Settings::default())
    }
    fn save(&self, _: &Settings) -> Result<(), SettingsError> {
        Ok(())
    }
}

struct NoExporter;

impl Exporter for NoExporter {
    fn name(&self) -> &str {
        "Nothing"
    }
    fn extension(&self) -> &str {
        "txt"
    }
    fn export(&self, _: &Scene, _: &[LevelBake], _: &Path) -> Result<(), ExportError> {
        Ok(())
    }
}

/// Writes nothing.
struct NoPrintWriter;

impl PrintWriter for NoPrintWriter {
    fn name(&self) -> &str {
        "Nothing"
    }
    fn extension(&self) -> &str {
        "pdf"
    }
    fn write(
        &self,
        _: &[Page],
        _: &dyn PageImages,
        _: &Path,
        _: &mut dyn FnMut(usize, usize),
    ) -> Result<(), ExportError> {
        Ok(())
    }
}

/// One open world, no folders, no scenes; sending succeeds.
struct FakeVtt;

impl VttLink for FakeVtt {
    fn id(&self) -> &str {
        "fake"
    }
    fn name(&self) -> &str {
        "Fake VTT"
    }
    fn exporter(&self) -> &dyn Exporter {
        &NoExporter
    }
    fn worlds(&self, _: &Connection) -> Result<Vec<World>, LinkError> {
        Ok(vec![World {
            id: "dev".into(),
            world: "dev".into(),
            title: "Dev".into(),
            version: "14.367".into(),
            system: "dnd5e".into(),
            online: true,
        }])
    }
    fn scene_id(&self, scene: &Scene) -> String {
        format!("{:016x}", scene.id.0 as u64)
    }
    fn scene_state(&self, _: &Connection, _: &World, _: &str) -> Result<SceneState, LinkError> {
        Ok(SceneState::Missing)
    }
    fn structure(&self, _: &Connection, _: &World) -> Result<VttStructure, LinkError> {
        Ok(VttStructure::default())
    }
    fn create_folder(
        &self,
        _: &Connection,
        _: &World,
        name: &str,
        _: Option<&VttFolder>,
    ) -> Result<VttFolder, LinkError> {
        Ok(VttFolder {
            path: vec![name.into()],
            id: "folder".into(),
        })
    }
    fn send(
        &self,
        _: &Connection,
        _: &Destination<'_>,
        _: &Scene,
        levels: &[LevelBake],
        _: &SeparateArt,
        _: &mut dyn FnMut(&str),
    ) -> Result<Sent, LinkError> {
        Ok(Sent {
            created: true,
            images: levels.len(),
            unchanged: 0,
            removed: 0,
        })
    }
}
