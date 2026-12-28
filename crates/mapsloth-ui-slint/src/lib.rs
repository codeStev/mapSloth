//! Driving adapter: Slint user interface (ADR-0015).
//!
//! Owns the window and the OpenGL context, translates input into use-case
//! calls, and lets the `Viewport` port draw the map underneath the UI.

mod activity;
mod assets;
mod autosave;
mod browse;
mod checklist;
mod collection;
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
mod intents;
mod layers;
mod legend;
mod light;
mod location;
mod mods;
mod note;
mod pack;
#[cfg(all(test, not(parity_warn)))]
mod parity;
mod portal;
mod print;
mod printers;
mod render;
mod services;
mod settings;
mod sound;
mod stamps;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
mod theme;
mod vsync;
mod vtt;
mod wall;
mod wheel;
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
};

use mapsloth_session::app::Camera;
use mapsloth_session::app::{
    AssetImages, AssetLibrary, CollectionStore, IdGenerator, ImageCache, MemorySecretStore,
    PackBuilder, PrefabStore, RecoveryStore, SceneRepository, SecretStore, Settings, SettingsStore,
    Viewport,
};
use mapsloth_session::domain::{color::Color, geometry::Point, id::LayerId, scene::GridKind};
use mapsloth_session::plugin_api::{
    Exporter, Importer, MapPackager, ModRuntime, PrintWriter, Service, Tool as PluginTool, VttLink,
};
use mapsloth_session::{Session, SessionPorts};
use slint::{BackendSelector, ComponentHandle, ModelRc};

/// Code generated from `ui/main.slint`.
mod generated {
    #![allow(missing_docs, clippy::all, clippy::absolute_paths)]
    slint::include_modules!();
}

use generated::{DocumentState, LibraryState, MainWindow, MapState, PaletteState, StatusState};

/// Mask color of new colorable objects until the user picks another
/// (first swatch of the palette in `ui/palette.slint`).
const DEFAULT_COLOR: &str = "#8a6a4b";

/// Opens another handle to the asset library, e.g. for importing on a
/// background thread.
pub use mapsloth_session::OpenLibrary;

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
    /// Keeps map collections (ADR-0119).
    pub collections: Arc<dyn CollectionStore>,
    /// Builds asset packs (ADR-0131).
    pub packs: Arc<dyn PackBuilder>,
    /// Keeps and runs mods (ADR-0134).
    pub mods: Arc<dyn ModRuntime>,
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
    /// Writes map collections for a VTT (ADR-0132).
    pub packager: Arc<dyn MapPackager>,
    /// Where the connections' API keys are kept (ADR-0078; `None`: in
    /// memory only).
    pub secrets: Option<Arc<dyn SecretStore>>,
}

/// The driven ports the UI keeps after startup (assets live in [`assets::Assets`]).
struct Ports {
    ids: Box<dyn IdGenerator>,
    viewport: Box<dyn Viewport>,
    open_library: OpenLibrary,
    images: Arc<dyn AssetImages>,
    exporters: Vec<Arc<dyn Exporter>>,
    settings: Box<dyn SettingsStore>,
    printer: Arc<dyn PrintWriter>,
}

/// The (generation, revision, target layer, session levels revision) the
/// layer rows were built for.
type LayersShown = (u64, u64, Option<LayerId>, u64);

/// Everything the UI callbacks share.
struct State {
    services: Ports,
    /// The open map and what happens to it (ADR-0098).
    session: Session,
    /// Map area size in logical pixels.
    map_size: Point,
    /// Left edge of the map area (window coordinates) at the last frame.
    map_left: Option<f64>,
    gesture: input::Gesture,
    /// The tools on the plugin API.
    hosted: hosted::Hosted,
    /// The inspector's File row last built (`None`: never built), so the
    /// library is asked only when it changes.
    located: RefCell<Option<Option<mapsloth_session::FileRow>>>,
    /// Scene state and target layer the layer rows were last built from.
    shown_layers: Cell<Option<LayersShown>>,
    /// Map size last pushed to the Map size row (so typing isn't overwritten).
    shown_size: Cell<Option<(u64, Point)>>,
    /// The cursor over the map (screen point, Ctrl held), for draft feedback.
    hover: Option<(Point, bool)>,
    /// Where the vision preview looks from (the last cursor position on the map).
    vision_from: Option<Point>,
    /// The tool wheel as last shown (ADR-0105).
    wheel_shown: RefCell<Option<mapsloth_session::ToolWheel>>,
    /// Seconds between autosaves (a setting).
    autosave_seconds: u32,
    /// The settings as stored last.
    kept_settings: Option<Settings>,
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
    /// The map collection shown (ADR-0119).
    collection: collection::Collection,
    /// The mods shown (ADR-0134).
    mods: mods::Mods,
    /// The activities shown (ADR-0137).
    activities: activity::Activities,
    /// The pack builder shown (ADR-0131).
    pack: pack::Pack,
}

type Shared = Rc<RefCell<State>>;

impl State {
    /// The view, fitted to the map area if there is none yet.
    fn camera(&mut self) -> &mut Camera {
        self.session.fitted_camera(self.map_size)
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

    /// Another map is open: what was shown belongs to the old one (the
    /// session forgets its selection and view itself).
    fn document_replaced(&mut self) {
        self.gesture = input::Gesture::None;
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
        collections,
        packs,
        mods,
        settings,
        importers,
        tools,
        prefabs,
        services: service_plugins,
        themes_dir,
        links,
        secrets,
        printer,
        packager,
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
    let grid = Rc::new(assets::AssetGrid::new(assets.clone()));
    ui.global::<LibraryState>()
        .set_asset_rows(ModelRc::from(grid.clone()));
    let browse = Rc::new(browse::FilterTree::default());
    ui.global::<LibraryState>()
        .set_filter_rows(ModelRc::from(browse.clone()));
    let mut services = Ports {
        ids,
        viewport,
        open_library,
        images,
        exporters,
        settings,
        printer,
    };
    let mut session = Session::with_new_map(
        SessionPorts {
            repository,
            recovery,
            collections,
            packs,
            mods,
            importers,
            tools,
            prefabs,
            exporters: services.exporters.clone(),
            open_library: services.open_library.clone(),
            images: Arc::clone(&services.images),
            printer: Arc::clone(&services.printer),
            packager,
            links,
            secrets: secrets.unwrap_or_else(|| Arc::new(MemorySecretStore::default())),
            services: service_plugins,
            changed: session_changed(&ui),
        },
        services.ids.as_mut(),
    );
    session.restore_color(Color::from_hex(DEFAULT_COLOR));
    let state: Shared = Rc::new(RefCell::new(State {
        services,
        session,
        map_size: Point::new(1.0, 1.0),
        map_left: None,
        gesture: input::Gesture::None,
        hosted: hosted::Hosted::default(),
        located: RefCell::new(None),
        vision_from: None,
        wheel_shown: RefCell::new(None),
        shown_layers: Cell::new(None),
        shown_size: Cell::new(None),
        hover: None,
        autosave_seconds: 30,
        kept_settings: None,
        status: String::new(),
        assets,
        grid,
        browse,
        stamps: Rc::new(stamps::StampShelf::default()),
        checklist: checklist::Checklist::default(),
        palette: commands::Palette::default(),
        themes: theme::Themes::default(),
        vtt: vtt::Vtt::default(),
        sounds: sound::Sounds::default(),
        print: print::PrintMode::default(),
        collection: collection::Collection::default(),
        pack: pack::Pack::default(),
        mods: mods::Mods::default(),
        activities: Default::default(),
    }));

    if let Some(path) = open {
        let mut s = state.borrow_mut();
        if let Err(e) = files::open_file(&ui, &mut s, &path) {
            files::error_dialog("Could not open map", &e.to_string());
        }
    }
    if library_is_empty {
        state.borrow_mut().status = "Your asset library is empty: use “Import packs…” (Dungeondraft packs) or “Folder…” (images).".into();
    }
    intents::connect(&ui, &state);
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
    collection::connect(&ui, &state);
    pack::connect(&ui, &state);
    mods::connect(&ui, &state);
    activity::connect(&ui, &state);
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
        // What there is to know from starting outlasts the tool's hint.
        let said = std::mem::take(&mut s.status);
        hosted::start(&ui, &mut s);
        intents::send(
            &ui,
            &mut s,
            mapsloth_session::Intent::SearchAssets(String::new()),
        );
        if !said.is_empty() {
            s.status = said;
        }
    }
    // Before the window shows: restoring may replace the document.
    autosave::offer_restore(&ui, &mut state.borrow_mut());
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
    let document_state = ui.global::<DocumentState>();
    let library_state = ui.global::<LibraryState>();
    let status_state = ui.global::<StatusState>();
    let editor = state.session.document().editor();
    document_state.set_title(state.session.document().title().into());
    document_state.set_can_undo(editor.undo_label().is_some());
    document_state.set_can_redo(editor.redo_label().is_some());
    if status_state.get_text().as_str() != state.status {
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
        status_state.set_words(ModelRc::new(slint::VecModel::from(words)));
    }
    status_state.set_text(state.status.clone().into());
    let scene = state.session.document().scene();
    ui.global::<MapState>()
        .set_level(scene.level.name.clone().into());
    let layer = state.session.target_layer();
    ui.global::<MapState>()
        .set_layer_locked(layer.as_ref().is_some_and(|l| l.locked));
    ui.global::<MapState>()
        .set_layer(layer.map(|l| l.name).unwrap_or_default().into());
    // The result is in the activities.
    let import = state.session.import_view().filter(|i| i.running);
    library_state.set_importing(import.is_some());
    library_state.set_import_text(import.map(|i| i.text.as_str()).unwrap_or_default().into());
    library_state.set_import_share(import.and_then(|i| i.share).unwrap_or_default());
    ui.global::<PaletteState>().set_current(
        state
            .session
            .color()
            .map(Color::to_hex)
            .unwrap_or_default()
            .into(),
    );
    color_wheel::show_current(ui, state.session.color());
    ui.global::<PaletteState>()
        .set_hint(hosted::palette_hint(ui, state).into());
    edit::show_selection_color(ui, state);
    location::show_selection_file(ui, state);
    stamps::show(ui, state);
    print::show(ui, state);
    vtt::show(ui, state);
    checklist::show(ui, state);
    commands::show(ui, state);
    library_state.set_selected_asset(
        state
            .session
            .picked_asset()
            .map(|h| h.as_str().to_string())
            .unwrap_or_default()
            .into(),
    );
    input::show_guides(ui, state);
    wall::show_outlines(ui, state);
    wall::show_overlaps(ui, state);
    document_state.set_grid_kind(match state.session.document().scene().grid.kind {
        GridKind::Square => 0,
        GridKind::HexRow => 1,
        GridKind::HexColumn => 2,
        GridKind::None => 3,
    });
    note::show(ui, state);
    portal::show(ui, state);
    legend::show(ui, state);
    wheel::show(ui, state);
    layers::show(ui, state);
    collection::show(ui, state);
    pack::show(ui, state);
    mods::show(ui, state);
    activity::show(ui, state);
    edit::show_size(ui, state);
    hosted::show(ui, state);
    document_state.set_darkness_index(edit::shown_darkness(state));
    library_state.set_filter_summary(state.session.filters().summary().into());
    library_state.set_asset_note(state.session.library_note().into());
    let count = state.grid.count();
    library_state
        .set_asset_count(format!("{count} asset{}", if count == 1 { "" } else { "s" }).into());
    ui.window().request_redraw();
}

/// The session's change signal (ADR-0098): posts one `session-changed`
/// to the UI thread per batch of news.
fn session_changed(ui: &MainWindow) -> mapsloth_session::Changed {
    let weak = ui.as_weak();
    let posted = Arc::new(AtomicBool::new(false));
    Arc::new(move || {
        if !posted.swap(true, Ordering::AcqRel) {
            let posted = posted.clone();
            let _ = weak.upgrade_in_event_loop(move |ui| {
                posted.store(false, Ordering::Release);
                ui.invoke_session_changed();
            });
        }
    })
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
