//! Window tests (ADR-0087): the real window and its callbacks on Slint's
//! testing backend, with in-memory ports and a fake VTT. No display, no
//! OpenGL: the map isn't drawn.
//!
//! Every window test runs on the one thread that owns the testing backend
//! (`testing::on_ui_thread`); the tests themselves stay separate.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use i_slint_backend_testing::ElementHandle;
use mapsloth_application::{
    bake::{LevelBake, SeparateArt},
    document::new_scene,
    pack_builder::{PackAsset, PackBuilder, PackDraft, PackFormat},
    ports::PrefabStore,
    ports::{
        AssetError, AssetFacets, AssetImages, AssetLibrary, AssetLocation, AssetQuery,
        AssetSummary, DecodedImage, ImportReport, PackInfo, SequentialIdGenerator, Viewport,
        ViewportError, ViewportFrame,
    },
    print::{bake::PageImages, model::Page},
    progress::{Progress, Steps},
    secrets::MemorySecretStore,
    settings::{Settings, SettingsError, SettingsStore},
    testing::{
        MemoryCollectionStore, MemoryPrefabStore, MemoryRecoveryStore, MemorySceneRepository,
    },
    walls::{WallSnap, add_wall},
};
use mapsloth_session::domain::scene::{ContentHash, Scene};
use mapsloth_session::domain::{color::Appearance, geometry::Point};
use mapsloth_session::plugin_api::{
    Capability, Connection, Destination, ExportError, Exporter, ImageFormat, LinkError, MapCommand,
    MapPackage, MapPackager, ModError, ModInfo, ModParts, ModRuntime, PackageInfo, Panel,
    PanelEvent, PointerEvent, PrintWriter, SceneState, Sent, ToolContext, ToolView, VttFolder,
    VttLink, VttStructure, Widget, World,
};
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{
    ComponentHandle, LogicalSize, Model, VecModel,
    private_unstable_api::re_exports::{ItemTreeRc, Orientation, WindowInner},
};

use super::*;
use crate::{
    generated::{
        ActivityState, AssetPlace, ChecklistState, CollectionState, CommandState, ConnectionState,
        DocumentState, EditState, ExportState, Hovered, InspectorState, LayoutState, LevelState,
        LibraryState, MapState, ModState, PackState, PaletteState, PanelWidget, PrintState,
        StatusState, ToolState, ViewState, WidgetKind,
    },
    intents::{send, with_session},
    testing::TestWindow,
};
use mapsloth_session::{Answer, Intent, ViewSwitches, scenario::Reply, score};

pub(crate) use crate::testing::{on_ui_thread, settle};

/// [`settle`], then builds what `if`s and `for`s show, as drawing does:
/// layouts only count those once built.
fn settle_drawn(app: &App) {
    settle();
    WindowInner::from_pub(app.ui.window()).ensure_tree_instantiated();
}

/// The window with in-memory ports, one fake VTT and no map file.
pub(crate) fn window() -> App {
    build(services(), None).expect("the window builds")
}

fn services() -> Services {
    let repository = Arc::new(MemorySceneRepository::default());
    Services {
        repository: repository.clone(),
        ids: Box::new(SequentialIdGenerator::default()),
        viewport: Box::new(NoViewport),
        library: Box::new(EmptyLibrary),
        images: Arc::new(NoImages),
        open_library: Arc::new(|| Ok(Box::new(EmptyLibrary) as Box<dyn AssetLibrary + Send>)),
        exporters: vec![Arc::new(NoExporter)],
        recovery: Box::new(MemoryRecoveryStore::default()),
        collections: Arc::new(MemoryCollectionStore::with_maps(repository)),
        settings: Box::new(NoSettings),
        importers: Vec::new(),
        tools: Vec::new(),
        prefabs: Box::new(MemoryPrefabStore::default()),
        services: Vec::new(),
        themes_dir: None,
        links: vec![Arc::new(FakeVtt)],
        secrets: Some(Arc::new(MemorySecretStore::default())),
        printer: Arc::new(NoPrintWriter),
        packs: Arc::new(FakePackBuilder),
        packager: Arc::new(NoMapPackager),
        mods: Arc::new(OneModRuntime),
    }
}

/// Takes every file for an image and writes nothing.
struct FakePackBuilder;

impl PackBuilder for FakePackBuilder {
    fn images(&self, path: &Path) -> Result<Vec<PackAsset>, AssetError> {
        let name = path.file_stem().unwrap_or_default();
        Ok(vec![PackAsset {
            file: path.into(),
            offset: None,
            size: 1,
            name: name.to_string_lossy().into(),
            category: "objects".into(),
            tags: vec!["Town".into()],
        }])
    }
    fn open(&self, _: &Path) -> Result<PackDraft, AssetError> {
        Err(AssetError::Invalid("no pack".into()))
    }
    fn write(
        &self,
        _: &PackDraft,
        _: &Path,
        _: PackFormat,
        _: &mut Progress<'_>,
    ) -> Result<(), AssetError> {
        Ok(())
    }
    fn picture(&self, _: &PackAsset, _: u32) -> Result<DecodedImage, AssetError> {
        Err(AssetError::Invalid("no picture".into()))
    }
}

/// What the fake tools were told, oldest first.
type ToolLog = Arc<Mutex<Vec<String>>>;

/// A tool that writes down what it gets; `panel`: it has a number field
/// `size` (shown in cells, kept in half cells).
struct FakeTool {
    id: &'static str,
    name: &'static str,
    key: char,
    panel: bool,
    log: ToolLog,
}

impl PluginTool for FakeTool {
    fn id(&self) -> &str {
        self.id
    }
    fn name(&self) -> &str {
        self.name
    }
    fn shortcut(&self) -> Option<char> {
        Some(self.key)
    }
    fn hint(&self) -> &str {
        "Click to try"
    }
    fn pointer(&mut self, _: &mut ToolContext, _: &PointerEvent) {}
    fn panel(&self, _: &ToolView) -> Panel {
        let mut panel = Panel::default();
        if self.panel {
            panel.widgets.push(Widget::Number {
                id: "size".into(),
                label: "Size".into(),
                min: 0.0,
                max: 10.0,
                limit: 20.0,
                value: 1.0,
                scale: 2.0,
                unit: "cells".into(),
            });
        }
        panel
    }
    fn panel_event(&mut self, _: &mut ToolContext, event: &PanelEvent) {
        self.log
            .lock()
            .unwrap()
            .push(format!("{}: {event:?}", self.name));
    }
}

/// The window with a Select (1), a Wall (2) and a Place (3) tool.
fn window_with_tools() -> (App, ToolLog) {
    let log = ToolLog::default();
    let tool = |id, name, key, panel| -> Box<dyn PluginTool> {
        Box::new(FakeTool {
            id,
            name,
            key,
            panel,
            log: Arc::clone(&log),
        })
    };
    let mut services = services();
    services.tools = vec![
        tool(mapsloth_session::SELECT_TOOL, "Select", '1', false),
        tool("mapsloth.wall", "Wall", '2', true),
        tool(mapsloth_session::PLACE_TOOL, "Place", '3', false),
    ];
    (build(services, None).expect("the window builds"), log)
}

/// Whether the window shows an element labelled `label` (dialogs
/// included).
fn shows(app: &App, label: &str) -> bool {
    ElementHandle::find_by_accessible_label(&app.ui, label)
        .next()
        .is_some()
}

/// Moves the pointer over what is labelled `label`.
fn hover(app: &App, label: &str) {
    let element = ElementHandle::find_by_accessible_label(&app.ui, label)
        .next()
        .unwrap_or_else(|| panic!("{label} shows"));
    let (at, size) = (element.absolute_position(), element.size());
    app.ui.window().dispatch_event(WindowEvent::PointerMoved {
        position: slint::LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0),
    });
    settle();
}

#[test]
fn an_icon_under_the_pointer_shows_its_name() {
    on_ui_thread(|| {
        let app = window();
        app.ui
            .window()
            .set_size(slint::LogicalSize::new(1600.0, 900.0));
        settle_drawn(&app);
        let name = || app.ui.global::<Hovered>().get_name().to_string();
        hover(&app, "Fold the library");
        assert_eq!(name(), "Fold the library");
        hover(&app, "Hide the layer");
        assert_eq!(name(), "Hide the layer");
        hover(&app, "Ready for the VTT?");
        assert_eq!(name(), "", "it says so itself");
        app.ui.global::<DocumentState>().set_can_undo(true);
        hover(&app, "Undo (Ctrl+Z)");
        assert_eq!(name(), "Undo (Ctrl+Z)");
    });
}

#[test]
fn update_in_the_vtt_without_a_connection_opens_vtt_connections() {
    on_ui_thread(|| {
        let app = window();
        assert!(!shows(&app, "VTT connections"));
        // Once a crash: the dialog's handler borrowed the state this one held.
        app.ui.global::<ExportState>().invoke_vtt_quick_send();
        settle();
        assert!(shows(&app, "VTT connections"), "the dialog is open");
        assert_eq!(
            app.ui.global::<ConnectionState>().get_note(),
            "No connection yet: add one."
        );
    });
}

#[test]
fn update_in_the_vtt_without_a_world_picked_opens_the_export_dialog() {
    on_ui_thread(|| {
        let app = window();
        app.ui.global::<ConnectionState>().invoke_add();
        app.ui.global::<ExportState>().set_target(0);
        app.ui.global::<ExportState>().invoke_vtt_quick_send();
        settle();
        assert_eq!(
            app.ui.global::<ExportState>().get_target(),
            1,
            "sending to the connection"
        );
        assert!(shows(&app, "Export map"), "the export dialog is open");
    });
}

#[test]
fn a_renamed_connection_shows_its_new_name_in_the_menu() {
    on_ui_thread(|| {
        let app = window();
        app.ui.global::<ConnectionState>().invoke_add();
        assert_eq!(names(&app), ["Fake VTT"]);
        app.ui
            .global::<ConnectionState>()
            .set_name("Home server".into());
        app.ui.global::<ConnectionState>().invoke_apply();
        assert_eq!(names(&app), ["Home server"], "right away, not on reopening");
    });
}

#[test]
fn the_send_dialog_lists_the_worlds_and_sends_to_the_picked_one() {
    on_ui_thread(|| {
        let app = window();
        app.ui.global::<ConnectionState>().invoke_add();
        app.ui
            .global::<ConnectionState>()
            .set_url("http://relay:3010".into());
        app.ui.global::<ConnectionState>().set_key("secret".into());
        app.ui.global::<ConnectionState>().invoke_apply();
        assert_eq!(
            app.ui.global::<ConnectionState>().get_key().as_str(),
            "",
            "the key was taken"
        );
        app.ui.global::<ExportState>().set_target(1);
        app.ui.global::<ExportState>().invoke_vtt_opened();
        app.ui.global::<ExportState>().invoke_vtt_target_changed();
        settle_until(|| !app.ui.global::<ExportState>().get_vtt_busy());
        assert_eq!(
            app.ui.global::<ExportState>().get_vtt_worlds().row_count(),
            1
        );
        assert_eq!(
            app.ui.global::<ExportState>().get_vtt_note().as_str(),
            "1 world, 1 open. Pick the one to send to."
        );
        let blocked = || app.ui.global::<ExportState>().get_vtt_blocked();
        assert_eq!(blocked(), "Pick a world to send to.");
        app.ui.global::<ExportState>().set_vtt_world(0);
        app.ui.global::<ExportState>().invoke_vtt_world_picked();
        settle_until(|| app.ui.global::<ExportState>().get_vtt_rows().row_count() == 1);
        assert_eq!(blocked(), "", "nothing in the way of sending");
        assert_eq!(
            app.ui
                .global::<ExportState>()
                .get_vtt_rows()
                .row_data(0)
                .unwrap()
                .label
                .as_str(),
            "Scenes (top level)"
        );
        app.ui
            .global::<ExportState>()
            .set_vtt_scene_name("Cave".into());
        app.ui.global::<ExportState>().invoke_vtt_send();
        settle_until(|| {
            app.ui.global::<ActivityState>().get_summary() == "Send to Fake VTT: Cave – done"
        });
        assert_eq!(
            app.state.borrow().session.document().scene().name,
            "Cave",
            "the map takes the name it was sent under"
        );
    });
}

#[test]
fn check_connection_says_what_to_enter_first() {
    on_ui_thread(|| {
        let app = window();
        app.ui.global::<ConnectionState>().invoke_add();
        app.ui.global::<ConnectionState>().invoke_check();
        assert!(
            app.ui
                .global::<ConnectionState>()
                .get_note()
                .starts_with("Enter the relay's address first"),
            "{}",
            app.ui.global::<ConnectionState>().get_note()
        );
        app.ui
            .global::<ConnectionState>()
            .set_url("http://relay:3010".into());
        app.ui.global::<ConnectionState>().invoke_check();
        assert_eq!(
            app.ui.global::<ConnectionState>().get_note(),
            "Enter the relay's API key first"
        );
        app.ui.global::<ConnectionState>().set_key("secret".into());
        app.ui.global::<ConnectionState>().invoke_check();
        settle_until(|| !app.ui.global::<ConnectionState>().get_busy());
        assert!(
            app.ui
                .global::<ConnectionState>()
                .get_note()
                .starts_with("Connected. 1 world"),
            "{}",
            app.ui.global::<ConnectionState>().get_note()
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
            app.ui.global::<LevelState>().set_open(map_open);
            app.ui
                .global::<LayoutState>()
                .set_tool_panel_open(tool_panel_open);
            app.ui
                .global::<LayoutState>()
                .set_right_folded(right_folded);
            app.ui
                .global::<LayoutState>()
                .set_bottom_folded(bottom_folded);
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
        app.ui.global::<LayoutState>().set_left_dock_width(347.0);
        app.ui.global::<LayoutState>().set_right_dock_width(240.0);
        // A wide library header, as with a large library and a tool that
        // takes assets.
        app.ui
            .global::<LibraryState>()
            .set_tool_category("Objects".into());
        app.ui
            .global::<LibraryState>()
            .set_asset_count("133466 assets".into());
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

#[test]
fn the_inspector_shows_its_rows_before_the_levels_do() {
    on_ui_thread(|| {
        let app = window();
        app.ui.show().expect("the window shows");
        app.ui.window().set_size(LogicalSize::new(1600.0, 1000.0));
        let rows: Vec<PanelWidget> = (1..=5)
            .map(|i| PanelWidget {
                kind: WidgetKind::Button,
                label: format!("Row {i}").into(),
                enabled: true,
                ..PanelWidget::default()
            })
            .collect();
        let tool = app.ui.global::<ToolState>();
        tool.set_widgets_selected(ModelRc::new(VecModel::from(rows)));
        let place = AssetPlace {
            pack: "Tavern".into(),
            file: "/packs/tavern.dungeondraft_pack".into(),
            inside: "textures/objects/barrel.png".into(),
        };
        let places = ModelRc::new(VecModel::from(vec![place.clone(), place]));
        app.ui.global::<InspectorState>().set_places(places);
        for _ in 0..3 {
            settle_drawn(&app);
        }
        let panel = ElementHandle::find_by_element_type_name(&app.ui, "ActiveToolPanel")
            .last()
            .expect("the inspector's rows");
        let row = ElementHandle::find_by_accessible_label(&app.ui, "Row 5")
            .next()
            .expect("the last row");
        let end = row.absolute_position().y + row.size().height;
        let room = panel.absolute_position().y + panel.size().height;
        assert!(
            end <= room,
            "the last row ends at {end}, the panel at {room}"
        );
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
fn levels_are_added_switched_and_their_heights_typed() {
    on_ui_thread(|| {
        let app = window();
        let levels = || -> Vec<(String, String, bool)> {
            app.ui
                .global::<LevelState>()
                .get_level_rows()
                .iter()
                .map(|r| (r.name.to_string(), r.meta.to_string(), r.current))
                .collect()
        };
        assert_eq!(
            levels(),
            [("Ground floor".to_string(), "0 ft".to_string(), true)]
        );
        app.ui.global::<LevelState>().invoke_level_added();
        assert_eq!(levels().len(), 2);
        assert_eq!(
            levels()[0],
            ("Level 2".to_string(), "+10 ft".to_string(), true)
        );
        assert_eq!(
            app.ui.global::<LevelState>().get_level_names().row_count(),
            2
        );
        assert_eq!(app.ui.global::<LevelState>().get_level_index(), 1);
        assert_eq!(
            app.ui.global::<LevelState>().get_move_level_index(),
            0,
            "another level to move to"
        );
        app.ui.global::<LevelState>().invoke_level_switched(0);
        assert_eq!(
            app.ui.global::<StatusState>().get_text().as_str(),
            "Level: Ground floor"
        );
        assert_eq!(
            app.ui.global::<LevelState>().get_level_name().as_str(),
            "Ground floor"
        );
        app.ui
            .global::<LevelState>()
            .invoke_level_heights("-12,5".into(), "8".into());
        assert_eq!(
            app.ui.global::<LevelState>().get_level_elevation().as_str(),
            "-12.5"
        );
        // Wrong text: the fields show the level's values again.
        app.ui
            .global::<LevelState>()
            .set_level_elevation("low".into());
        app.ui
            .global::<LevelState>()
            .invoke_level_heights("low".into(), "8".into());
        assert_eq!(
            app.ui.global::<LevelState>().get_level_elevation().as_str(),
            "-12.5"
        );
        assert_eq!(
            app.ui.global::<StatusState>().get_text().as_str(),
            "Type numbers for the floor and the height"
        );
    });
}

#[test]
fn a_background_job_s_result_reaches_the_window() {
    on_ui_thread(|| {
        let app = window();
        {
            // As if the folder dialog had answered (it can't open here).
            let mut s = app.state.borrow_mut();
            with_session(&app.ui, &mut s, |session, cx| {
                session.dispatch(Intent::ImportFolder, cx);
                // The folder question is answered here, not by a dialog.
                while session.next_event().is_some() {}
                let answer = Answer::Path(Some("/images/forest".into()));
                session.dispatch(Intent::Answer(answer), cx);
            });
            assert!(s.session.importing());
            refresh(&app.ui, &s);
        }
        assert!(app.ui.global::<LibraryState>().get_importing());
        assert_eq!(
            app.ui.global::<LibraryState>().get_import_text().as_str(),
            "Looking at 1 source…"
        );
        // The job's change signal reaches the UI thread, which polls.
        settle_until(|| !app.state.borrow().session.importing());
        let activity = app.ui.global::<ActivityState>();
        assert_eq!(activity.get_summary(), "Import: forest – failed");
        assert!(activity.get_fresh());
        let row = activity.get_rows().row_data(0).unwrap();
        assert_eq!((row.state, row.can_retry), (3, true));
        assert!(
            row.text
                .starts_with("Imported 0 sources, 0 new assets – 1 failed"),
            "{}",
            row.text
        );
        // Looked at, it stays without asking for attention; Clear takes it away.
        activity.invoke_seen();
        assert!(!activity.get_fresh());
        activity.invoke_clear();
        assert_eq!(activity.get_summary(), "");
        assert!(!app.ui.global::<LibraryState>().get_importing());
    });
}

#[test]
fn the_palette_runs_a_command_and_the_checklist_shows_its_rows() {
    on_ui_thread(|| {
        let app = window();
        app.ui.global::<CommandState>().invoke_opened();
        assert!(app.ui.global::<CommandState>().get_rows().row_count() > 0);
        app.ui
            .global::<CommandState>()
            .invoke_search("grid hex col".into());
        let first = app
            .ui
            .global::<CommandState>()
            .get_rows()
            .row_data(0)
            .unwrap();
        assert_eq!(first.label.as_str(), "Grid: Hex columns (flat tops)");
        app.ui.global::<CommandState>().invoke_run(0);
        assert_eq!(
            app.ui.global::<DocumentState>().get_grid_kind(),
            2,
            "the session changed the grid"
        );
        // A command the window does itself comes back to it.
        app.ui
            .global::<CommandState>()
            .invoke_search("fit the map".into());
        app.ui.global::<CommandState>().invoke_run(0);
        settle();
        app.ui.global::<ChecklistState>().invoke_opened();
        let titles: Vec<String> = app
            .ui
            .global::<ChecklistState>()
            .get_rows()
            .iter()
            .map(|r| r.title.to_string())
            .collect();
        assert_eq!(titles[0], "Walls: no overlaps");
        assert_eq!(app.ui.global::<ChecklistState>().get_issues(), 0);
    });
}

#[test]
fn the_wall_check_marks_overlaps_and_fixes_them() {
    on_ui_thread(|| {
        let app = window();
        {
            let mut s = app.state.borrow_mut();
            let State {
                session, services, ..
            } = &mut *s;
            let points = [
                WallSnap::Grid(Point::new(1.0, 1.0)),
                WallSnap::Grid(Point::new(6.0, 1.0)),
            ];
            for _ in 0..2 {
                add_wall(
                    session.document_mut().editor_mut(),
                    services.ids.as_mut(),
                    &points,
                    Default::default(),
                )
                .unwrap();
            }
        }
        app.ui.global::<ViewState>().set_wall_check(true);
        app.ui.global::<StatusState>().invoke_next_wall_issue();
        assert_eq!(app.ui.global::<StatusState>().get_overlap_count(), 1);
        assert_eq!(
            app.ui.global::<StatusState>().get_text().as_str(),
            "Issue 1 of 1: Overlapping wall"
        );
        app.ui.global::<StatusState>().invoke_fix_overlaps();
        assert_eq!(app.ui.global::<StatusState>().get_overlap_count(), 0);
        assert!(!app.ui.global::<StatusState>().get_wall_issues());
    });
}

#[test]
fn a_layer_is_set_to_send_its_objects_as_tiles() {
    on_ui_thread(|| {
        let app = window();
        let rows = || {
            use slint::Model;
            app.ui
                .global::<LevelState>()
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
        app.ui
            .global::<LevelState>()
            .invoke_layer_targeted(gm.2.into());
        assert!(
            app.ui.global::<LevelState>().get_layer_tiles()
                && app
                    .ui
                    .global::<LevelState>()
                    .get_layer_tiles_note()
                    .contains("hidden tiles")
        );
        let objects = rows().into_iter().find(|r| r.0 == "Objects").unwrap();
        assert_eq!(objects.1, "");
        app.ui
            .global::<LevelState>()
            .invoke_layer_targeted(objects.2.into());
        assert!(
            !app.ui.global::<LevelState>().get_layer_tiles()
                && app.ui.global::<LevelState>().get_layer_tiles_possible()
        );
        app.ui
            .global::<LevelState>()
            .invoke_layer_tiles_toggled(true);
        let objects = rows().into_iter().find(|r| r.0 == "Objects").unwrap();
        assert_eq!(objects.1, "tiles");
        assert!(app.ui.global::<LevelState>().get_layer_tiles());
        app.ui.global::<DocumentState>().invoke_undo();
        assert_eq!(
            rows().into_iter().find(|r| r.0 == "Objects").unwrap().1,
            "",
            "undone"
        );
        // The lock beside the eye.
        let locked = || {
            use slint::Model;
            let mut rows = app
                .ui
                .global::<LevelState>()
                .get_layer_rows()
                .iter()
                .collect::<Vec<_>>();
            rows.retain(|r| r.name == "Objects");
            rows.remove(0)
        };
        assert!(!locked().locked);
        app.ui
            .global::<LevelState>()
            .invoke_layer_locked_toggled(locked().id);
        assert!(locked().locked);
        let overhead = rows().into_iter().find(|r| r.0 == "Overhead").unwrap();
        app.ui
            .global::<LevelState>()
            .invoke_layer_targeted(overhead.2.into());
        assert!(
            !app.ui.global::<LevelState>().get_layer_tiles_possible(),
            "Overhead stays in the image"
        );
    });
}

#[test]
fn the_place_tool_s_picked_asset_shows_where_it_is_stored() {
    on_ui_thread(|| {
        let (app, _) = window_with_tools();
        assert_eq!(
            app.ui.global::<InspectorState>().get_places().row_count(),
            0
        );
        app.ui
            .global::<LibraryState>()
            .invoke_pick_asset(format!("sha256-{}", "a".repeat(64)).into());
        settle();
        assert_eq!(
            app.ui.global::<ToolState>().get_current().as_str(),
            "mapsloth.place"
        );
        let files: Vec<String> = app
            .ui
            .global::<InspectorState>()
            .get_places()
            .iter()
            .map(|p| p.file.to_string())
            .collect();
        assert_eq!(files, vec!["/nowhere/test.dungeondraft_pack".to_string()]);
        assert!(
            app.ui
                .global::<InspectorState>()
                .get_places_title()
                .starts_with("Picked asset"),
            "{}",
            app.ui.global::<InspectorState>().get_places_title()
        );
        // Another tool: the picked asset isn't the inspector's any more.
        app.ui
            .global::<ToolState>()
            .set_current("mapsloth.select".into());
        app.ui.global::<ToolState>().invoke_switched();
        settle();
        assert_eq!(
            app.ui.global::<InspectorState>().get_places().row_count(),
            0
        );
    });
}

#[test]
fn the_window_shows_the_tool_the_session_switched_to() {
    on_ui_thread(|| {
        let (app, _) = window_with_tools();
        assert_eq!(
            app.ui.global::<ToolState>().get_current().as_str(),
            mapsloth_session::SELECT_TOOL
        );
        assert_eq!(
            app.ui.global::<ToolState>().get_title().as_str(),
            "Select (1)"
        );
        assert!(
            app.ui.global::<ToolState>().invoke_shortcut("2".into()),
            "W is a shortcut"
        );
        settle();
        assert_eq!(
            app.ui.global::<ToolState>().get_current().as_str(),
            "mapsloth.wall"
        );
        assert_eq!(
            app.ui.global::<ToolState>().get_title().as_str(),
            "Wall (2)"
        );
        assert_eq!(
            app.ui.global::<StatusState>().get_text().as_str(),
            "Click to try"
        );
        assert!(!app.ui.global::<ToolState>().invoke_shortcut("9".into()));
        // The Wall tool doesn't use Esc: it leaves the tool.
        app.ui.global::<EditState>().invoke_cancel();
        settle();
        assert_eq!(
            app.ui.global::<ToolState>().get_current().as_str(),
            mapsloth_session::SELECT_TOOL
        );
        assert_eq!(
            app.ui.global::<StatusState>().get_text().as_str(),
            "Left the Wall tool – Select tool"
        );
        // Clicking a tool's button switches too.
        app.ui
            .global::<ToolState>()
            .set_current("mapsloth.wall".into());
        app.ui.global::<ToolState>().invoke_switched();
        settle();
        assert_eq!(
            app.ui.global::<ToolState>().get_title().as_str(),
            "Wall (2)"
        );
    });
}

#[test]
fn a_number_typed_into_the_tool_panel_reaches_the_tool() {
    on_ui_thread(|| {
        let (app, log) = window_with_tools();
        *app.state.borrow_mut().session.camera_mut() = Some(Default::default());
        app.ui.global::<ToolState>().invoke_shortcut("2".into());
        settle();
        app.ui
            .global::<ToolState>()
            .invoke_number("size".into(), "3".into());
        settle();
        assert_eq!(
            *log.lock().unwrap(),
            [
                r#"Wall: Slider { id: "size", value: 1.5 }"#,
                r#"Wall: SliderDone { id: "size" }"#
            ]
        );
        app.ui
            .global::<ToolState>()
            .invoke_number("size".into(), "three".into());
        settle();
        assert_eq!(
            app.ui.global::<StatusState>().get_text().as_str(),
            "Enter a number"
        );
    });
}

#[test]
fn the_edit_menu_edits_the_map_through_the_session() {
    on_ui_thread(|| {
        let (app, _) = window_with_tools();
        {
            let mut s = app.state.borrow_mut();
            let State {
                session, services, ..
            } = &mut *s;
            let asset = ContentHash::parse(&format!("sha256-{}", "a".repeat(64))).unwrap();
            for x in [1.0, 2.0] {
                session
                    .document_mut()
                    .place_object(
                        services.ids.as_mut(),
                        asset.clone(),
                        Point::new(x, 1.0),
                        Appearance::default(),
                    )
                    .unwrap();
            }
        }
        let objects = || app.state.borrow().session.document().scene().objects.len();
        app.ui.global::<EditState>().invoke_select_all();
        assert_eq!(
            app.ui.global::<StatusState>().get_text().as_str(),
            "2 objects selected"
        );
        app.ui.global::<EditState>().invoke_copy(false);
        app.ui.global::<EditState>().invoke_paste();
        assert_eq!(
            app.ui.global::<StatusState>().get_text().as_str(),
            "Pasted 2 objects"
        );
        assert_eq!(objects(), 4);
        assert!(app.ui.global::<DocumentState>().get_can_undo());
        app.ui.global::<DocumentState>().invoke_undo();
        assert_eq!(objects(), 2);
        assert!(app.ui.global::<DocumentState>().get_can_redo());
        app.ui.global::<EditState>().invoke_cancel();
        assert_eq!(
            app.ui.global::<StatusState>().get_text().as_str(),
            "Nothing selected"
        );
        app.ui.global::<EditState>().invoke_delete();
        assert_eq!(
            app.ui.global::<StatusState>().get_text().as_str(),
            "Nothing selected"
        );
        assert_eq!(objects(), 2);
    });
}

#[test]
fn the_library_shows_what_the_session_searched_for() {
    on_ui_thread(|| {
        let (app, _) = window_with_tools();
        settle_until(|| app.ui.global::<LibraryState>().get_asset_count().as_str() == "1 asset");
        app.ui
            .global::<LibraryState>()
            .invoke_search_assets("crate".into());
        settle_until(|| app.state.borrow().session.assets_shown().len() == 1);
        assert_eq!(
            app.ui.global::<LibraryState>().get_asset_rows().row_count(),
            1
        );
        let row = app
            .ui
            .global::<LibraryState>()
            .get_asset_rows()
            .row_data(0)
            .unwrap();
        assert_eq!(row.cells.row_data(0).unwrap().name.as_str(), "Crate");
        app.ui
            .global::<LibraryState>()
            .invoke_pick_asset(format!("sha256-{}", "a".repeat(64)).into());
        assert_eq!(
            app.ui.global::<ToolState>().get_current().as_str(),
            mapsloth_session::PLACE_TOOL
        );
        assert_eq!(
            app.ui.global::<StatusState>().get_text().as_str(),
            "Placing “Crate”: click on the map (Esc or Select (1) to stop)"
        );
    });
}

#[test]
fn an_asset_dragged_onto_the_map_is_placed() {
    on_ui_thread(|| {
        let (app, _) = window_with_tools();
        app.ui
            .window()
            .set_size(slint::LogicalSize::new(1600.0, 1000.0));
        settle_drawn(&app);
        let (x, y) = (
            app.ui.get_map_x() + app.ui.get_map_width() / 2.0,
            app.ui.get_map_y() + 40.0,
        );
        assert!(app.ui.get_map_width() > 100.0, "the map area is laid out");
        let hash = format!("sha256-{}", "a".repeat(64));
        let objects = || app.state.borrow().session.document().scene().objects.len();
        app.ui
            .global::<LibraryState>()
            .invoke_drag_asset(hash.as_str().into(), x, y, false);
        assert_eq!(objects(), 1, "a preview over the map");
        app.ui.global::<LibraryState>().invoke_drag_asset(
            hash.as_str().into(),
            -10.0,
            -10.0,
            false,
        );
        assert_eq!(objects(), 0, "outside it, none");
        app.ui
            .global::<LibraryState>()
            .invoke_drag_asset(hash.as_str().into(), x, y, false);
        app.ui.global::<LibraryState>().invoke_drop_asset();
        assert_eq!(objects(), 1);
        assert_eq!(
            app.ui.global::<StatusState>().get_text().as_str(),
            "Placed – Ctrl+Z takes it back"
        );
        app.ui.global::<DocumentState>().invoke_undo();
        assert_eq!(objects(), 0);
    });
}

#[test]
fn the_stamps_tab_shows_the_saved_stamps_and_finds_them_by_name() {
    on_ui_thread(|| {
        let store = MemoryPrefabStore::default();
        let mut ids = SequentialIdGenerator::default();
        for name in ["Barrel stack", "Altar"] {
            let mut stamp = new_scene(&mut ids);
            stamp.name = name.into();
            store.save(&stamp).unwrap();
        }
        let mut services = services();
        services.prefabs = Box::new(store);
        let app = build(services, None).expect("the window builds");
        app.ui.global::<LibraryState>().set_tab(1);
        app.ui.global::<LibraryState>().invoke_tab_changed(1);
        assert_eq!(app.ui.global::<LibraryState>().get_stamp_total(), 2);
        assert_eq!(app.ui.global::<LibraryState>().get_stamp_count(), 2);
        app.ui.global::<LibraryState>().invoke_stamp_columns(5);
        assert_eq!(
            app.ui.global::<LibraryState>().get_stamp_rows().row_count(),
            1
        );
        app.ui
            .global::<LibraryState>()
            .invoke_search_stamps("barrel".into());
        assert_eq!(app.ui.global::<LibraryState>().get_stamp_count(), 1);
        let row = app
            .ui
            .global::<LibraryState>()
            .get_stamp_rows()
            .row_data(0)
            .unwrap();
        let cell = row.cells.row_data(0).unwrap();
        assert_eq!(cell.name.as_str(), "Barrel stack");
        assert_eq!(cell.size.as_str(), "0 objects");
        app.ui
            .global::<LibraryState>()
            .invoke_pick_stamp(cell.hash.clone());
        assert_eq!(
            app.ui.global::<StatusState>().get_text().as_str(),
            "No tool stamps prefabs"
        );
    });
}

#[test]
fn a_right_clicked_asset_shows_where_it_is_stored() {
    on_ui_thread(|| {
        let app = window();
        app.ui
            .global::<LibraryState>()
            .invoke_locate_asset(format!("sha256-{}", "a".repeat(64)).into());
        assert!(
            app.ui.global::<LibraryState>().get_located_shown(),
            "the card opens"
        );
        let places: Vec<(String, String, String)> = {
            use slint::Model;
            app.ui
                .global::<LibraryState>()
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
            .global::<LibraryState>()
            .invoke_reveal_file("/nowhere/test.dungeondraft_pack".into());
        assert!(
            app.ui
                .global::<StatusState>()
                .get_text()
                .starts_with("Could not open the file manager"),
            "{}",
            app.ui.global::<StatusState>().get_text()
        );
    });
}

fn names(app: &App) -> Vec<String> {
    use slint::Model;
    app.ui
        .global::<ConnectionState>()
        .get_names()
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
        // Where the level lies can be changed, and is shown.
        let place = |app: &App| {
            let p = app.ui.global::<PrintState>();
            let poster = p.get_assembled().row_data(0).unwrap();
            poster.places.row_data(0).unwrap()
        };
        let turned = place(&app).height;
        p.invoke_turn_level(place(&app).level);
        settle_until(|| !p.get_busy());
        if p.get_by_hand() {
            assert_eq!(place(&app).width, turned);
            p.invoke_arrange();
            settle_until(|| !p.get_busy());
        }
        assert!(!p.get_by_hand());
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
    fn import(&mut self, _: &Path, _: &mut Progress<'_>) -> Result<ImportReport, AssetError> {
        Err(AssetError::Io("no imports in window tests".into()))
    }
    fn packs(&self) -> Result<Vec<PackInfo>, AssetError> {
        Ok(Vec::new())
    }
    fn denies_third_party(&self, _: &Path) -> Result<Option<String>, AssetError> {
        Ok(None)
    }
    /// One crate, whatever is searched for.
    fn search(&self, _: &AssetQuery) -> Result<Vec<AssetSummary>, AssetError> {
        Ok(vec![AssetSummary {
            hash: ContentHash::parse(&format!("sha256-{}", "a".repeat(64))).unwrap(),
            name: "Crate".into(),
            category: "objects".into(),
            pack: "pack".into(),
            width: 256,
            height: 256,
            colorable: false,
            wall_mounted: false,
            tintable: false,
        }])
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
        _: &mut Progress<'_>,
    ) -> Result<(), ExportError> {
        Ok(())
    }
}

/// Packages nothing.
struct NoMapPackager;

impl MapPackager for NoMapPackager {
    fn name(&self) -> &str {
        "Nothing"
    }
    fn extension(&self) -> &str {
        "zip"
    }
    fn exporter(&self) -> &dyn Exporter {
        &NoExporter
    }
    fn with_images(&self, _: ImageFormat) -> Arc<dyn MapPackager> {
        Arc::new(Self)
    }
    fn start(&self, _: &PackageInfo, path: &Path) -> Result<Box<dyn MapPackage>, ExportError> {
        Err(ExportError::Io(format!(
            "no packages at {}",
            path.display()
        )))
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
        _: &mut Steps<'_>,
    ) -> Result<Sent, LinkError> {
        Ok(Sent {
            created: true,
            images: levels.len(),
            unchanged: 0,
            removed: 0,
        })
    }
}

#[test]
fn the_palette_shows_the_session_s_swatches_and_the_assets_own_colours() {
    on_ui_thread(|| {
        let app = window();
        let shown: Vec<String> = app
            .ui
            .global::<PaletteState>()
            .get_colors()
            .iter()
            .map(|c| c.hex.to_string())
            .collect();
        let mut expected: Vec<String> = mapsloth_session::PALETTE
            .iter()
            .map(|c| (*c).to_string())
            .collect();
        // Last: the assets' own colours.
        expected.push(String::new());
        assert_eq!(shown, expected, "the same swatches as Android");
    });
}

#[test]
fn the_wheel_opens_with_the_button_chosen_in_the_view_menu() {
    use slint::platform::PointerEventButton as Button;
    on_ui_thread(|| {
        let (app, _) = window_with_tools();
        app.state.borrow_mut().map_size = Point::new(1000.0, 700.0);
        let press = |button| {
            app.ui
                .global::<MapState>()
                .invoke_press(button, 500.0, 350.0, false, false);
            app.ui
                .global::<MapState>()
                .invoke_release(button, 500.0, 350.0, false, false);
            settle_drawn(&app);
        };
        press(Button::Forward);
        assert!(!app.ui.global::<MapState>().get_wheel_open());
        press(Button::Back);
        assert!(
            app.ui.global::<MapState>().get_wheel_open(),
            "Back by default"
        );
        press(Button::Back);
        assert!(
            !app.ui.global::<MapState>().get_wheel_open(),
            "again closes it"
        );
        app.ui.global::<ViewState>().set_wheel_button(1);
        press(Button::Back);
        assert!(!app.ui.global::<MapState>().get_wheel_open());
        press(Button::Forward);
        assert!(app.ui.global::<MapState>().get_wheel_open());
        let kept = settings::collect(&app.ui, &app.state.borrow());
        assert_eq!(kept.layout["toolWheelButton"], "forward");
    });
}

#[test]
fn a_collection_shows_beside_the_map_and_its_rows_switch_maps() {
    on_ui_thread(|| {
        let window = TestWindow::new(services()).expect("the window builds");
        let app = window.app();
        app.ui.window().set_size(LogicalSize::new(1280.0, 800.0));
        settle_drawn(app);
        assert!(shows(app, "Open collection…"), "says what one is for");
        window.script_answers(PathBuf::from("/maps"));
        window.reply(Reply::SaveAsSuggested);
        window.command("new-collection");
        let c = app.ui.global::<CollectionState>();
        assert!(c.get_open());
        for name in ["gate", "inn"] {
            c.invoke_new_map(name.into(), 10, 8);
        }
        settle_drawn(app);
        let rows = |app: &App| -> Vec<(String, bool)> {
            let rows = app.ui.global::<CollectionState>().get_rows();
            rows.iter().map(|r| (r.name.into(), r.current)).collect()
        };
        let row = |name: &str, current| (name.to_string(), current);
        let first = row("Campaign", false);
        assert_eq!(
            rows(app),
            [first.clone(), row("gate", false), row("inn", true)]
        );
        window.click("gate");
        assert_eq!(rows(app), [first, row("gate", true), row("inn", false)]);
        assert_eq!(window.title(), "gate");
        c.invoke_pick(0);
        c.invoke_rename("The war".into());
        settle_drawn(app);
        assert!(shows(app, "The war"));
        // A new category waits for its name: what is typed replaces it.
        window.click("Add to the collection");
        window.click("New category");
        settle_drawn(app);
        let tool = app.state.borrow().session.active_tool().map(|t| t.id);
        for key in ["D", "o", "n", "g"]
            .map(Into::into)
            .into_iter()
            .chain([Key::Return.into()])
        {
            let key: slint::SharedString = key;
            let window = app.ui.window();
            window.dispatch_event(WindowEvent::KeyPressed { text: key.clone() });
            window.dispatch_event(WindowEvent::KeyReleased { text: key });
        }
        settle_drawn(app);
        assert!(rows(app).contains(&row("Dong", false)), "{:?}", rows(app));
        assert_eq!(app.state.borrow().session.active_tool().map(|t| t.id), tool);
        // The export dialog takes this map or all of them.
        window.command("package");
        settle_drawn(app);
        let e = app.ui.global::<ExportState>();
        assert!(e.get_all_maps());
        assert_eq!(e.get_collection(), "The war");
        assert!(shows(app, e.get_collection_format().as_str()));
        assert!(shows(
            app,
            "Every map becomes a scene, in folders like the categories"
        ));
        app.ui.invoke_close_export();
        window.command("export");
        assert!(!e.get_all_maps());
        app.ui.invoke_close_export();
        assert_eq!(window.end_script(), (Vec::new(), Vec::new()));
    });
}

#[test]
fn the_pack_builder_names_and_tags_what_is_picked() {
    on_ui_thread(|| {
        let window = TestWindow::new(services()).expect("the window builds");
        let app = window.app();
        app.ui.window().set_size(LogicalSize::new(1280.0, 800.0));
        window.command("pack-builder");
        settle_drawn(app);
        assert!(shows(app, "Pack builder"));
        let p = app.ui.global::<PackState>();
        let art = tempfile::tempdir().expect("a folder");
        for name in ["Barrel.png", "Crate.png"] {
            fs::write(art.path().join(name), "").expect("a file");
        }
        window.script_answers(art.path().into());
        window.reply(Reply::Packs);
        window.click("Add images…");
        let started = Instant::now();
        while p.get_rows().row_count() < 2 && started.elapsed().as_secs() < 10 {
            thread::sleep(Duration::from_millis(5));
            settle_drawn(app);
        }
        assert_eq!(p.get_rows().row_count(), 2, "{}", p.get_note());
        window.click("Barrel");
        assert_eq!((p.get_picked(), p.get_picked_name()), (1, "Barrel".into()));
        assert!(shows(app, "PICKED IMAGE"));
        // Typed, then the next image picked: what was typed counts.
        p.set_picked_tags("Town, Wood".into());
        window.click("Crate");
        let rows = p.get_rows();
        let meta = |i| rows.row_data(i).expect("a row").meta;
        assert!(meta(0).contains("Wood"), "{}", meta(0));
        assert!(!meta(1).contains("Wood"), "{}", meta(1));
        p.invoke_pick(0, true);
        settle_drawn(app);
        assert_eq!((p.get_picked(), p.get_picked_tags()), (2, "Town".into()));
        p.invoke_set_colorable(true);
        assert!(meta(0).contains("Colorable") && meta(1).contains("Colorable"));
        assert!(p.get_unsaved());
        assert_eq!(window.end_script(), (Vec::new(), Vec::new()));
    });
}

/// One installed mod with a command; nothing can be installed.
struct OneModRuntime;

impl ModRuntime for OneModRuntime {
    fn folder(&self) -> &Path {
        Path::new("/home/ada/mods")
    }

    fn installed(&self) -> Vec<ModInfo> {
        vec![ModInfo {
            id: "cave".into(),
            name: "Cave maker".into(),
            version: "1.2".into(),
            author: "Ada".into(),
            description: "Digs caves.".into(),
            capabilities: vec![Capability::EditMap],
        }]
    }

    fn inspect(&self, _: &Path) -> Result<ModInfo, ModError> {
        Err(ModError::Invalid("not a mod".into()))
    }

    fn install(&self, path: &Path) -> Result<ModInfo, ModError> {
        self.inspect(path)
    }

    fn remove(&self, _: &str) -> Result<(), ModError> {
        Ok(())
    }

    fn start(&self, _: &str, _: &[Capability]) -> Result<ModParts, ModError> {
        Ok(ModParts {
            commands: vec![Box::new(DigMapCommand)],
            ..ModParts::default()
        })
    }

    fn log(&self, _: &str) -> Vec<String> {
        vec!["dug at dawn".into()]
    }
}

struct DigMapCommand;

impl MapCommand for DigMapCommand {
    fn id(&self) -> &str {
        "mod:cave:dig"
    }

    fn title(&self) -> &str {
        "Dig a cave"
    }

    fn run(&mut self, _: &mut ToolContext) -> Result<String, ModError> {
        Ok("Dug a cave".into())
    }
}

#[test]
fn the_mod_manager_switches_a_mod_on_and_its_command_runs() {
    on_ui_thread(|| {
        let window = TestWindow::new(services()).expect("the window builds");
        let app = window.app();
        app.ui.window().set_size(LogicalSize::new(1280.0, 800.0));
        window.command("mods");
        settle_drawn(app);
        // Only in the folder, never allowed: off.
        let m = app.ui.global::<ModState>();
        assert!(!m.get_rows().row_data(0).expect("the mod").on);
        assert!(shows(app, "Digs caves."));
        assert!(shows(app, "Installed mods are copied to /home/ada/mods"));
        assert_eq!(m.get_commands().row_count(), 0);
        window.click("Cave maker");
        let started = Instant::now();
        while m.get_commands().row_count() == 0 && started.elapsed().as_secs() < 10 {
            thread::sleep(Duration::from_millis(5));
            settle_drawn(app);
        }
        assert!(m.get_rows().row_data(0).expect("the mod").on);
        window.click("Log");
        settle_drawn(app);
        assert!(shows(app, "dug at dawn"));
        let command = m.get_commands().row_data(0).expect("its command");
        assert_eq!(command.label, "Dig a cave");
        m.invoke_run(command.id);
        settle_drawn(app);
        assert_eq!(window.status(), "Dug a cave");
        window.script_answers(PathBuf::from("/maps"));
        window.reply(Reply::Allow);
        window.click("Remove");
        settle_drawn(app);
        assert_eq!(m.get_rows().row_count(), 0);
        assert_eq!(m.get_commands().row_count(), 0);
    });
}

/// The menus' entries that only look around or set the window up.
const NOT_COMMANDS: [&str; 5] = [
    "Comfortable",
    "Compact",
    "Back (mouse button 4)",
    "Forward (mouse button 5)",
    "Another button",
];

#[test]
fn the_palette_finds_every_menu_entry_by_its_name() {
    on_ui_thread(|| {
        let app = window();
        let menus = include_str!("../ui/menu-bar.slint");
        let entries: Vec<&str> = menus
            .split("MenuEntry { text: \"")
            .skip(1)
            .filter_map(|rest| rest.split('"').next())
            .chain(["Import packs…"])
            .filter(|label| !NOT_COMMANDS.contains(label))
            .collect();
        assert!(entries.len() > 30, "the menus' entries: {entries:?}");
        let commands = app
            .state
            .borrow()
            .session
            .commands(&ViewSwitches::default());
        let missing: Vec<&str> = entries
            .into_iter()
            .filter(|label| {
                let query = label.trim_end_matches('…');
                !commands.iter().any(|c| score(query, &c.label).is_some())
            })
            .collect();
        assert_eq!(missing, Vec::<&str>::new(), "Ctrl+K doesn't find them");
    });
}

#[test]
fn escape_closes_the_dialogs() {
    on_ui_thread(|| {
        let app = window();
        let shown = |what: &str| {
            ElementHandle::find_by_accessible_label(&app.ui, what)
                .next()
                .is_some()
        };
        for (command, button) in [
            ("mods", "Install mods…"),
            ("pack-builder", "Add images…"),
            ("vtt-connections", "Add"),
            ("map-size", "Remove"),
            ("export", "Choose file and export…"),
        ] {
            app.ui.invoke_ui_command(command.into());
            settle();
            assert!(shown(button), "{command} is open");
            for event in [
                WindowEvent::KeyPressed {
                    text: Key::Escape.into(),
                },
                WindowEvent::KeyReleased {
                    text: Key::Escape.into(),
                },
            ] {
                app.ui.window().dispatch_event(event);
            }
            settle();
            assert!(!shown(button), "Esc closes {command}");
        }
    });
}

#[test]
fn the_arrow_keys_walk_an_open_list() {
    on_ui_thread(|| {
        let app = window();
        app.ui.invoke_ui_command("map-size".into());
        settle();
        let side = || app.ui.global::<DocumentState>().get_map_edge_side();
        app.ui.global::<DocumentState>().set_map_edge_side(0);
        let list = ElementHandle::find_by_element_type_name(&app.ui, "Select")
            .find(|e| e.accessible_value().as_deref() == Some("Left"))
            .expect("the sides");
        let press = |key: Key| {
            let text: slint::SharedString = key.into();
            let window = app.ui.window();
            window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            window.dispatch_event(WindowEvent::KeyReleased { text });
            settle();
        };
        let open = || {
            list.invoke_accessible_default_action();
            settle();
        };
        open();
        press(Key::DownArrow);
        press(Key::DownArrow);
        assert_eq!(side(), 0, "nothing is taken yet");
        press(Key::Return);
        assert_eq!(side(), 2, "Enter takes the entry");
        open();
        press(Key::UpArrow);
        press(Key::Escape);
        assert_eq!(side(), 2, "Esc takes none");
        let dialog = ElementHandle::find_by_accessible_label(&app.ui, "Remove");
        assert!(dialog.count() > 0, "Esc closed only the list");
    });
}

#[test]
fn escape_leaves_a_field_first_and_keeps_its_text() {
    on_ui_thread(|| {
        let app = window();
        app.ui.window().set_size(LogicalSize::new(1280.0, 800.0));
        settle_drawn(&app);
        let search = ElementHandle::find_by_element_id(&app.ui, "AssetBrowser::search")
            .next()
            .expect("the library's search");
        let at = search.absolute_position();
        let position = slint::LogicalPosition::new(at.x + 60.0, at.y + 8.0);
        let button = PointerEventButton::Left;
        let window = app.ui.window();
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
        let press = |text: slint::SharedString| {
            window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            window.dispatch_event(WindowEvent::KeyReleased { text });
            settle();
        };
        let searched = || search.accessible_value().unwrap_or_default();
        let marks = || app.ui.global::<ViewState>().get_editor_marks();
        let before = marks();
        press("h".into());
        assert_eq!((searched().as_str(), marks()), ("h", before), "typed");
        press(Key::Escape.into());
        press("h".into());
        assert_eq!(searched().as_str(), "h", "the field was left");
        assert_ne!(marks(), before, "the key is the map's again");
    });
}

#[test]
fn a_locked_layer_is_named_on_the_map_and_unlocked_there() {
    on_ui_thread(|| {
        let app = window();
        let map = app.ui.global::<MapState>();
        assert!(!map.get_layer_locked());
        {
            let mut s = app.state.borrow_mut();
            let id = s.session.target_layer().unwrap().id;
            send(&app.ui, &mut s, Intent::ToggleLayerLocked(id));
            refresh(&app.ui, &s);
        }
        assert!(map.get_layer_locked());
        map.invoke_unlock_layer();
        assert!(!map.get_layer_locked());
    });
}

#[test]
fn print_mode_leaves_the_room_to_the_preview() {
    on_ui_thread(|| {
        let app = window();
        app.ui.window().set_size(LogicalSize::new(1280.0, 800.0));
        settle_drawn(&app);
        let (width, height) = (app.ui.get_map_width(), app.ui.get_map_height());
        assert!(shows(&app, "Open collection…") && shows(&app, "Assets"));
        app.ui.invoke_ui_command("print".into());
        settle_drawn(&app);
        assert!(app.ui.get_map_width() > width + 200.0);
        assert!(app.ui.get_map_height() > height + 200.0);
        assert!(!shows(&app, "Open collection…"), "no map dock");
        assert!(!shows(&app, "Assets"), "no library");
        app.ui.global::<PrintState>().invoke_leave();
        settle_drawn(&app);
        assert_eq!(app.ui.get_map_width(), width, "as before");
        assert_eq!(app.ui.get_map_height(), height);
    });
}

#[test]
fn what_there_is_to_know_at_the_start_outlasts_the_tool_s_hint() {
    on_ui_thread(|| {
        let said = window().ui.global::<StatusState>().get_text();
        assert!(said.starts_with("Your asset library is empty"), "{said}");
    });
}
