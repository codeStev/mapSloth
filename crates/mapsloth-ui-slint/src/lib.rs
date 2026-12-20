//! Driving adapter: Slint user interface (ADR-0015).
//!
//! Owns the window and the OpenGL context, translates input into use-case
//! calls, and lets the `Viewport` port draw the map underneath the UI.

mod assets;
mod autosave;
mod below;
mod browse;
mod checklist;
mod color_wheel;
mod commands;
mod door;
mod edit;
mod export;
mod files;
mod fill;
mod hints;
mod hosted;
mod import;
mod input;
mod layers;
mod legend;
mod light;
mod location;
mod note;
mod path;
mod portal;
mod print;
mod render;
mod services;
mod settings;
mod sound;
mod stamps;
mod theme;
mod vsync;
mod vtt;
mod wall;
#[cfg(test)]
mod window_tests;

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

use mapsloth_application::{
    camera::Camera,
    document::{Document, new_scene},
    images::ImageCache,
    ports::{
        AssetError, AssetImages, AssetLibrary, IdGenerator, PrefabStore, RecoveryStore,
        SceneRepository, Viewport,
    },
    secrets::SecretStore,
    selection::Selection,
    settings::SettingsStore,
    wall_check::Overlap,
};
use mapsloth_domain::{
    color::Color,
    geometry::Point,
    id::{DoorId, LayerId, LevelId},
    scene::{ContentHash, GridKind, Scene},
};
use mapsloth_plugin_api::{Exporter, Importer, PrintWriter, Service, Tool as PluginTool, VttLink};
use mapsloth_session::{Context, Session, SessionPorts};
use slint::{BackendSelector, ComponentHandle, ModelRc};

/// Code generated from `ui/main.slint`.
mod generated {
    #![allow(missing_docs, clippy::all, clippy::absolute_paths)]
    slint::include_modules!();
}

use generated::MainWindow;

/// Mask color of new colorable objects until the user picks another
/// (first swatch of the palette in `ui/main.slint`).
const DEFAULT_COLOR: &str = "#8a6a4b";

/// Opens another handle to the asset library, e.g. for importing on a
/// background thread.
pub type OpenLibrary =
    Arc<dyn Fn() -> Result<Box<dyn AssetLibrary + Send>, AssetError> + Send + Sync>;

/// The driven ports the UI works with, provided by the composition root.
pub struct Services {
    /// Where maps are loaded from and saved to.
    pub repository: Arc<dyn SceneRepository>,
    /// Source of new ids.
    pub ids: Box<dyn IdGenerator>,
    /// Draws the map.
    pub viewport: Box<dyn Viewport>,
    /// The asset library (searching, sizes).
    pub library: Box<dyn AssetLibrary>,
    /// Decodes asset images on worker threads.
    pub images: Arc<dyn AssetImages>,
    /// Opens the library again for background imports.
    pub open_library: OpenLibrary,
    /// Export formats offered in the export dialog (first = default).
    pub exporters: Vec<Arc<dyn Exporter>>,
    /// Keeps autosave recovery copies.
    pub recovery: Box<dyn RecoveryStore>,
    /// Keeps user settings.
    pub settings: Box<dyn SettingsStore>,
    /// Map formats of other tools that Open… can import.
    pub importers: Vec<Arc<dyn Importer>>,
    /// Tools on the plugin API (ADR-0036).
    pub tools: Vec<Box<dyn PluginTool>>,
    /// The saved stamps (prefabs), shown in the library's Stamps tab.
    pub prefabs: Box<dyn PrefabStore>,
    /// Background plugins, e.g. the MCP server (ADR-0038).
    pub services: Vec<Box<dyn Service>>,
    /// Where the user's own themes are (`<config dir>/themes`, ADR-0063).
    pub themes_dir: Option<PathBuf>,
    /// Running VTTs a map can be sent to (ADR-0073).
    pub links: Vec<Arc<dyn VttLink>>,
    /// Writes printed posters (ADR-0091), e.g. as PDF.
    pub printer: Arc<dyn PrintWriter>,
    /// Where the connections' API keys are kept (ADR-0078; `None`: in
    /// memory only).
    pub secrets: Option<Arc<dyn SecretStore>>,
}

/// The driven ports the UI keeps after startup (assets live in [`assets::Assets`]).
struct Ports {
    repository: Arc<dyn SceneRepository>,
    ids: Box<dyn IdGenerator>,
    viewport: Box<dyn Viewport>,
    open_library: OpenLibrary,
    images: Arc<dyn AssetImages>,
    exporters: Vec<Arc<dyn Exporter>>,
    settings: Box<dyn SettingsStore>,
    printer: Arc<dyn PrintWriter>,
}

/// Overlapping walls and the (generation, revision, level) they were found for.
type OverlapCache = (Option<(u64, u64, LevelId)>, Vec<Overlap>);

/// Everything the UI callbacks share.
struct State {
    services: Ports,
    /// The open map and what happens to it (ADR-0098).
    session: Session,
    selection: Selection,
    /// `None` until the first frame knows the viewport size (then fitted).
    camera: Option<Camera>,
    /// Map area size in logical pixels.
    map_size: Point,
    /// Left edge of the map area (window coordinates) at the last frame.
    map_left: Option<f64>,
    gesture: input::Gesture,
    /// The tools on the plugin API.
    hosted: hosted::Hosted,
    /// Service plugins and whether they run.
    service_list: Vec<services::Hosted>,
    /// Asset placed by the Place tool.
    selected_asset: Option<ContentHash>,
    /// The asset the inspector's File row was last built for and whether
    /// it was the Place tool's picked one (`None`: never built), so the
    /// library is asked only when it changes.
    located: RefCell<Option<(Option<ContentHash>, bool)>>,
    /// Another map loaded to pick a link target from.
    link_choice: Option<portal::LinkChoice>,
    /// Scene state and target layer the layer rows were last built from.
    shown_layers: Cell<Option<(u64, u64, Option<LayerId>)>>,
    /// Map size last pushed to the Map size row (so typing isn't overwritten).
    shown_size: Cell<Option<(u64, Point)>>,
    /// The cursor over the map (screen point, Ctrl held), for draft feedback.
    hover: Option<(Point, bool)>,
    /// Copied objects (around the origin) and where their center was.
    clipboard: Option<(Scene, Point)>,
    /// The Wall check issue "Next" centered on last.
    wall_issue: Option<Point>,
    /// Overlapping walls of the current level and the document state they are for.
    overlaps: RefCell<OverlapCache>,
    /// Where the vision preview looks from (the last cursor position on the map).
    vision_from: Option<Point>,
    /// The door whose opening is being previewed, since when (ADR-0069).
    door_preview: Option<(DoorId, Instant)>,
    /// Mask color for new colorable objects; `None` keeps the original.
    color: Option<Color>,
    importing: bool,
    /// Seconds between autosaves (a setting).
    autosave_seconds: u32,
    /// An export is running on a background thread.
    exporting: bool,
    /// The levels below the current one, shown under it.
    below: below::Below,
    status: String,
    assets: Rc<assets::Assets>,
    grid: Rc<assets::AssetGrid>,
    browse: Rc<browse::FilterTree>,
    /// The library's Stamps tab.
    stamps: Rc<stamps::StampShelf>,
    /// "Ready for the VTT?": the last check.
    checklist: checklist::Checklist,
    /// The command palette's shown entries.
    palette: commands::Palette,
    /// The UI themes and which is chosen (ADR-0063).
    themes: theme::Themes,
    /// Sending the map to a running VTT (ADR-0073).
    vtt: vtt::Vtt,
    /// Door sound previews (ADR-0085).
    sounds: sound::Sounds,
    /// Print mode (ADR-0093).
    print: print::PrintMode,
}

type Shared = Rc<RefCell<State>>;

impl State {
    fn camera(&mut self) -> &mut Camera {
        let (scene_size, view) = (self.session.document().scene().size, self.map_size);
        self.camera
            .get_or_insert_with(|| Camera::fit(scene_size, view))
    }

    fn screen_to_world(&mut self, screen: Point) -> Point {
        let size = self.map_size;
        self.camera().screen_to_world(screen, size)
    }

    /// Replaces the document (new/open) and resets view and selection.
    /// Shows the session's status line, and starts afresh in the window if
    /// the session opened another map since `generation`.
    fn after_session(&mut self, generation: u64) {
        if let Some(status) = self.session.take_status() {
            self.status = status;
        }
        if self.session.document().generation() != generation {
            self.document_replaced();
        }
    }

    /// Another map is open: what was selected or shown belongs to the old one.
    fn document_replaced(&mut self) {
        self.selection.clear();
        self.selection.set_fill(None);
        self.selection.set_wall(None);
        self.selection.set_door(None);
        self.selection.set_light(None);
        self.selection.set_note(None);
        self.selection.set_path(None);
        self.selection.set_portal(None);
        self.link_choice = None;
        self.camera = None;
        self.gesture = input::Gesture::None;
    }

    fn selection_status(&self) -> String {
        match self.selection.ids().len() {
            0 => "Nothing selected".into(),
            1 => "1 object selected".into(),
            n => format!("{n} objects selected"),
        }
    }
}

/// Tells the user that MapSloth couldn't start (a native dialog; on
/// Windows release builds there is no console to print to).
pub fn startup_error(message: &str) {
    files::error_dialog("MapSloth could not start", message);
}

/// Runs the application window until it's closed. Opens `open` if given.
pub fn run(services: Services, open: Option<PathBuf>) -> Result<(), String> {
    // The map underlay needs an OpenGL context (ADR-0021).
    BackendSelector::new()
        .renderer_name("femtovg".into())
        .require_opengl()
        .select()
        .map_err(|e| format!("no OpenGL-capable display backend: {e}"))?;
    let app = build(services, open)?;
    render::connect(&app.ui, &app.state)?;
    let result = app.ui.run().map_err(|e| e.to_string());
    services::stop_all(&mut app.state.borrow_mut());
    result
}

/// The window, wired to its state, before it runs.
struct App {
    ui: MainWindow,
    state: Shared,
    _autosave: slint::Timer,
    _checklist: slint::Timer,
}

/// Makes the window and connects its callbacks: everything but drawing
/// the map (window tests build it on Slint's testing backend, ADR-0087).
fn build(services: Services, open: Option<PathBuf>) -> Result<App, String> {
    let ui = MainWindow::new().map_err(|e| e.to_string())?;
    let Services {
        repository,
        ids,
        viewport,
        library,
        images,
        open_library,
        exporters,
        recovery,
        settings,
        importers,
        tools,
        prefabs,
        services: service_plugins,
        themes_dir,
        links,
        secrets,
        printer,
    } = services;
    let workers = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .saturating_sub(1)
        .clamp(2, 8);
    let cache = ImageCache::new(Arc::clone(&images), workers, 384 << 20);
    wake_on_images(&ui, &cache);
    let assets = Rc::new(assets::Assets::new(library, cache));
    let library_is_empty = assets
        .library
        .borrow()
        .count(&Default::default())
        .unwrap_or(0)
        == 0;
    let worker = assets::SearchWorker::start(open_library.clone(), &ui);
    let grid = Rc::new(assets::AssetGrid::new(assets.clone(), worker));
    ui.set_asset_rows(ModelRc::from(grid.clone()));
    let browse = Rc::new(browse::FilterTree::new(grid.clone()));
    ui.set_filter_rows(ModelRc::from(browse.clone()));
    let mut services = Ports {
        repository: Arc::clone(&repository),
        ids,
        viewport,
        open_library,
        images,
        exporters,
        settings,
        printer,
    };
    let mut status = "Select (1): click/drag objects. Place (2): click to place. Pan (3) or right/middle drag. Scroll: zoom. Fill (4), Wall (5), Door (6), Light (7), Note (8).".to_string();
    let mut session = Session::new(
        SessionPorts {
            repository,
            recovery,
            importers,
        },
        Document::new(new_scene(services.ids.as_mut())),
    );
    if let Some(path) = open {
        let library = assets.library.borrow();
        let mut cx = Context {
            ids: services.ids.as_mut(),
            library: library.as_ref(),
        };
        match session.open(&path, &mut cx) {
            Ok(opened) => status = opened,
            Err(e) => files::error_dialog("Could not open map", &e.to_string()),
        }
        let _ = session.take_status();
    }
    let state: Shared = Rc::new(RefCell::new(State {
        services,
        session,
        selection: Selection::default(),
        camera: None,
        map_size: Point::new(1.0, 1.0),
        map_left: None,
        gesture: input::Gesture::None,
        hosted: hosted::Hosted::new(tools),
        service_list: services::hosted(service_plugins),
        selected_asset: None,
        located: RefCell::new(None),
        vision_from: None,
        door_preview: None,
        link_choice: None,
        shown_layers: Cell::new(None),
        shown_size: Cell::new(None),
        hover: None,
        clipboard: None,
        wall_issue: None,
        overlaps: RefCell::new((None, Vec::new())),
        color: Color::from_hex(DEFAULT_COLOR),
        importing: false,
        exporting: false,
        below: below::Below::default(),
        autosave_seconds: 30,
        status,
        assets,
        grid,
        browse,
        stamps: Rc::new(stamps::StampShelf::new(prefabs)),
        checklist: checklist::Checklist::default(),
        palette: commands::Palette::default(),
        themes: theme::Themes::default(),
        vtt: vtt::Vtt::new(links, secrets),
        sounds: sound::Sounds::default(),
        print: print::PrintMode::default(),
    }));

    if library_is_empty {
        state.borrow_mut().status = "Your asset library is empty: use “Import packs…” (Dungeondraft packs) or “Folder…” (images).".into();
    }
    files::connect(&ui, &state);
    import::connect(&ui, &state);
    edit::connect(&ui, &state);
    location::connect(&ui, &state);
    color_wheel::connect(&ui, &state);
    browse::connect(&ui, &state);
    stamps::connect(&ui, &state);
    commands::connect(&ui, &state);
    theme::connect(&ui, &state);
    theme::start(&ui, &mut state.borrow_mut(), themes_dir.as_deref());
    export::connect(&ui, &state);
    vtt::connect(&ui, &state);
    wall::connect(&ui, &state);
    door::connect(&ui, &state);
    light::connect(&ui, &state);
    layers::connect(&ui, &state);
    portal::connect(&ui, &state);
    print::connect(&ui, &state);
    hosted::connect(&ui, &state);
    services::connect(&ui, &state);
    input::connect(&ui, &state);
    refresh(&ui, &state.borrow());
    {
        let mut s = state.borrow_mut();
        match s.services.settings.load() {
            Ok(loaded) => settings::apply(&ui, &mut s, &loaded),
            Err(e) => s.status = e.to_string(),
        }
    }
    // Before the window shows: restoring may replace the document.
    autosave::offer_restore(&mut state.borrow_mut());
    refresh(&ui, &state.borrow());
    let autosave = autosave::start(&ui, &state);
    let checklist = checklist::connect(&ui, &state);
    Ok(App {
        ui,
        state,
        _autosave: autosave,
        _checklist: checklist,
    })
}

/// Pushes document state into the UI and requests a redraw.
fn refresh(ui: &MainWindow, state: &State) {
    let editor = state.session.document().editor();
    ui.set_document_title(state.session.document().title().into());
    ui.set_can_undo(editor.undo_label().is_some());
    ui.set_can_redo(editor.redo_label().is_some());
    if ui.get_status().as_str() != state.status {
        let words: Vec<generated::StatusWord> = hints::words(&state.status)
            .into_iter()
            .map(|word| {
                let parts: Vec<generated::StatusPart> = word
                    .into_iter()
                    .map(|p| generated::StatusPart {
                        text: p.text.into(),
                        key: p.key,
                    })
                    .collect();
                generated::StatusWord {
                    parts: ModelRc::new(slint::VecModel::from(parts)),
                }
            })
            .collect();
        ui.set_status_words(ModelRc::new(slint::VecModel::from(words)));
    }
    ui.set_status(state.status.clone().into());
    let scene = state.session.document().scene();
    ui.set_map_level(scene.level.name.clone().into());
    ui.set_map_layer(
        state
            .session
            .document()
            .object_layer()
            .ok()
            .and_then(|id| scene.layers.iter().find(|l| l.id == id))
            .map(|l| l.name.clone())
            .unwrap_or_default()
            .into(),
    );
    ui.set_importing(state.importing);
    ui.set_current_color(state.color.map(Color::to_hex).unwrap_or_default().into());
    color_wheel::show_current(ui, state.color);
    ui.set_palette_hint(hosted::palette_hint(ui, state).into());
    edit::show_selection_color(ui, state);
    location::show_selection_file(ui, state);
    ui.set_selected_asset(
        state
            .selected_asset
            .as_ref()
            .map(|h| h.as_str().to_string())
            .unwrap_or_default()
            .into(),
    );
    wall::show_outlines(ui, state);
    wall::show_overlaps(ui, state);
    ui.set_grid_kind(match state.session.document().scene().grid.kind {
        GridKind::Square => 0,
        GridKind::HexRow => 1,
        GridKind::HexColumn => 2,
        GridKind::None => 3,
    });
    note::show(ui, state);
    portal::show(ui, state);
    legend::show(ui, state);
    layers::show(ui, state);
    edit::show_size(ui, state);
    hosted::show(ui, state);
    ui.set_darkness_index(edit::darkness_index(
        state.session.document().scene().darkness,
    ));
    ui.set_filter_summary(state.grid.filters().summary().into());
    let count = state.grid.count();
    ui.set_asset_count(format!("{count} asset{}", if count == 1 { "" } else { "s" }).into());
    ui.window().request_redraw();
}

/// Decodes finish on worker threads; post one `images-ready` to the UI
/// thread per batch.
fn wake_on_images(ui: &MainWindow, cache: &ImageCache) {
    let weak = ui.as_weak();
    let posted = Arc::new(AtomicBool::new(false));
    cache.set_wake(move || {
        if !posted.swap(true, Ordering::AcqRel) {
            let posted = posted.clone();
            let _ = weak.upgrade_in_event_loop(move |ui| {
                posted.store(false, Ordering::Release);
                ui.invoke_images_ready();
            });
        }
    });
}

/// A zero-argument callback that needs the window and the mutable state.
fn action(
    ui: &MainWindow,
    state: &Shared,
    f: impl Fn(&MainWindow, &mut State) + 'static,
) -> impl Fn() + 'static {
    let g = with_state(ui, state, move |ui, s, ()| f(ui, s));
    move || g(())
}

/// Wraps a callback that needs the window and the mutable state, then refreshes.
fn with_state<A>(
    ui: &MainWindow,
    state: &Shared,
    f: impl Fn(&MainWindow, &mut State, A) + 'static,
) -> impl Fn(A) + 'static {
    let (weak, state) = (ui.as_weak(), state.clone());
    move |args| {
        let Some(ui) = weak.upgrade() else { return };
        let mut s = state.borrow_mut();
        f(&ui, &mut s, args);
        refresh(&ui, &s);
    }
}
