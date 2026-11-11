//! Driving adapter: Slint user interface (ADR-0015).
//!
//! Owns the window and the OpenGL context, translates input into use-case
//! calls, and lets the `Viewport` port draw the map underneath the UI.

mod assets;
mod autosave;
mod browse;
mod door;
mod edit;
mod export;
mod files;
mod fill;
mod import;
mod input;
mod layers;
mod light;
mod liquid;
mod note;
mod path;
mod portal;
mod render;
mod settings;
mod stamp;
mod terrain;
mod wall;

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use mapsloth_application::{
    autosave::Autosave as AutosaveState,
    camera::Camera,
    document::{Document, new_scene},
    images::ImageCache,
    ports::{
        AssetError, AssetImages, AssetLibrary, IdGenerator, PrefabStore, RecoveryStore,
        SceneRepository, Viewport,
    },
    scatter::Rng,
    selection::Selection,
    settings::SettingsStore,
    wall_check::Overlap,
    walls::WallSnap,
};
use mapsloth_domain::{
    color::Color,
    geometry::{Point, Rect},
    id::{DoorId, FillId, LayerId, LevelId, LightId, NoteId, PathId, PortalId, WallId},
    light::Light,
    scene::{ContentHash, GridKind},
    terrain::SLOTS,
};
use mapsloth_plugin_api::{Exporter, Importer};
use slint::{BackendSelector, ComponentHandle, ModelRc};

/// Code generated from `ui/main.slint`.
mod generated {
    #![allow(missing_docs, clippy::all, clippy::absolute_paths)]
    slint::include_modules!();
}

use generated::{MainWindow, Tool};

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
    pub repository: Box<dyn SceneRepository>,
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
    /// Keeps prefabs for the Stamp tool.
    pub prefabs: Box<dyn PrefabStore>,
}

/// The driven ports the UI keeps after startup (assets live in [`assets::Assets`]).
struct Ports {
    repository: Box<dyn SceneRepository>,
    ids: Box<dyn IdGenerator>,
    viewport: Box<dyn Viewport>,
    open_library: OpenLibrary,
    images: Arc<dyn AssetImages>,
    exporters: Vec<Arc<dyn Exporter>>,
    recovery: Box<dyn RecoveryStore>,
    settings: Box<dyn SettingsStore>,
    importers: Vec<Arc<dyn Importer>>,
    prefabs: Box<dyn PrefabStore>,
}

/// The textures of the terrain slots (`None` = no terrain yet).
type TerrainSlots = Option<[Option<ContentHash>; SLOTS]>;

/// Overlapping walls and the (generation, revision, level) they were found for.
type OverlapCache = (Option<(u64, u64, LevelId)>, Vec<Overlap>);

/// Everything the UI callbacks share.
struct State {
    services: Ports,
    document: Document,
    selection: Selection,
    /// `None` until the first frame knows the viewport size (then fitted).
    camera: Option<Camera>,
    /// Map area size in logical pixels.
    map_size: Point,
    gesture: input::Gesture,
    /// Asset placed by the Place tool.
    selected_asset: Option<ContentHash>,
    /// Points of the polygon being drawn with the Fill tool.
    fill_draft: Vec<Point>,
    /// The floor fill selected with the Select tool.
    selected_fill: Option<FillId>,
    /// Points of the wall being drawn with the Wall tool.
    wall_draft: Vec<WallSnap>,
    /// The wall selected with the Select tool.
    selected_wall: Option<WallId>,
    /// The door selected with the Select tool.
    selected_door: Option<DoorId>,
    /// The light selected with the Select tool.
    selected_light: Option<LightId>,
    /// Points of the path being drawn with the Path tool.
    path_draft: Vec<Point>,
    /// The path selected with the Select tool.
    selected_path: Option<PathId>,
    /// The entrance of the portal being drawn with the Portal tool.
    /// A drawn portal entrance and the level it is on, awaiting its target.
    portal_draft: Option<(Rect, LevelId)>,
    /// The Stamp tool's prefabs and the one picked.
    stamps: stamp::Stamps,
    /// The portal selected with the Select tool.
    selected_portal: Option<PortalId>,
    /// The portal whose label the panel shows.
    shown_portal: Cell<Option<PortalId>>,
    /// Another map loaded to pick a link target from.
    link_choice: Option<portal::LinkChoice>,
    /// The keyed note selected with the Select tool (shown in the editor).
    selected_note: Option<NoteId>,
    /// Typing in the note editor (an open "edit note" transaction).
    note_typing: bool,
    /// Note and scene revision the editor fields were last filled from.
    shown_note: Cell<(Option<NoteId>, u64)>,
    /// Scene state and target layer the layer rows were last built from.
    shown_layers: Cell<Option<(u64, u64, Option<LayerId>)>>,
    /// Map size last pushed to the Map size row (so typing isn't overwritten).
    shown_size: Cell<Option<(u64, Point)>>,
    /// Light radii last pushed to the tool panel.
    shown_light: Cell<Option<(LightId, f64, f64, f64)>>,
    /// The cursor over the map (screen point, Ctrl held), for draft feedback.
    hover: Option<(Point, bool)>,
    /// The lights as they were when the scale-all slider started moving.
    light_scale_base: Option<Vec<Light>>,
    /// Assets the Scatter tool mixes (empty: the picked asset).
    scatter_assets: Vec<ContentHash>,
    /// The Path tool's texture (the picked asset while empty).
    path_texture: Option<ContentHash>,
    /// The Scatter list last pushed, and whether its thumbnails were ready.
    shown_scatter: RefCell<Option<(Vec<ContentHash>, bool)>>,
    /// The Wall check issue "Next" centered on last.
    wall_issue: Option<Point>,
    /// Overlapping walls of the current level and the document state they are for.
    overlaps: RefCell<OverlapCache>,
    /// Randomness for the Scatter tool.
    rng: Rng,
    /// Terrain slots the slot tiles were last filled from, and whether all
    /// their thumbnails were decoded.
    shown_slots: RefCell<Option<(TerrainSlots, bool)>>,
    /// Where the vision preview looks from (the last cursor position on the map).
    vision_from: Option<Point>,
    /// Mask color for new colorable objects; `None` keeps the original.
    color: Option<Color>,
    importing: bool,
    /// What was autosaved last.
    autosave: AutosaveState,
    /// Seconds between autosaves (a setting).
    autosave_seconds: u32,
    /// An export is running on a background thread.
    exporting: bool,
    status: String,
    assets: Rc<assets::Assets>,
    grid: Rc<assets::AssetGrid>,
    browse: Rc<browse::FilterTree>,
}

type Shared = Rc<RefCell<State>>;

impl State {
    fn camera(&mut self) -> &mut Camera {
        let (scene_size, view) = (self.document.scene().size, self.map_size);
        self.camera
            .get_or_insert_with(|| Camera::fit(scene_size, view))
    }

    fn screen_to_world(&mut self, screen: Point) -> Point {
        let size = self.map_size;
        self.camera().screen_to_world(screen, size)
    }

    /// Replaces the document (new/open) and resets view and selection.
    fn set_document(&mut self, document: Document) {
        self.document = document;
        self.selection.clear();
        self.fill_draft.clear();
        self.selected_fill = None;
        self.wall_draft.clear();
        self.selected_wall = None;
        self.selected_door = None;
        self.selected_light = None;
        self.selected_note = None;
        self.path_draft.clear();
        self.selected_path = None;
        self.portal_draft = None;
        self.selected_portal = None;
        self.link_choice = None;
        self.note_typing = false;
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

/// Runs the application window until it's closed. Opens `open` if given.
pub fn run(services: Services, open: Option<PathBuf>) -> Result<(), String> {
    // The map underlay needs an OpenGL context (ADR-0021).
    BackendSelector::new()
        .renderer_name("femtovg".into())
        .require_opengl()
        .select()
        .map_err(|e| format!("no OpenGL-capable display backend: {e}"))?;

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
        prefabs,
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
        repository,
        ids,
        viewport,
        open_library,
        images,
        exporters,
        recovery,
        settings,
        importers,
        prefabs,
    };
    let mut status = "Select (1): click/drag objects. Place (2): click to place. Pan (3) or right/middle drag. Scroll: zoom. Fill (4), Wall (5), Door (6), Light (7), Note (8).".to_string();
    let document = match open {
        Some(path) => match Document::open(services.repository.as_ref(), &path) {
            Ok(doc) => {
                status = format!("Opened {}", path.display());
                doc
            }
            Err(e) => {
                files::error_dialog("Could not open map", &format!("{}: {e}", path.display()));
                Document::new(new_scene(services.ids.as_mut()))
            }
        },
        None => Document::new(new_scene(services.ids.as_mut())),
    };
    let seed = services.ids.next_id() as u64;
    let state: Shared = Rc::new(RefCell::new(State {
        services,
        document,
        selection: Selection::default(),
        camera: None,
        map_size: Point::new(1.0, 1.0),
        gesture: input::Gesture::None,
        selected_asset: None,
        fill_draft: Vec::new(),
        selected_fill: None,
        wall_draft: Vec::new(),
        selected_wall: None,
        selected_door: None,
        selected_light: None,
        vision_from: None,
        selected_note: None,
        path_draft: Vec::new(),
        selected_path: None,
        portal_draft: None,
        stamps: stamp::Stamps::default(),
        selected_portal: None,
        shown_portal: Cell::new(None),
        link_choice: None,
        note_typing: false,
        shown_note: Cell::new((None, 0)),
        shown_slots: RefCell::new(None),
        shown_layers: Cell::new(None),
        shown_size: Cell::new(None),
        shown_light: Cell::new(None),
        hover: None,
        light_scale_base: None,
        scatter_assets: Vec::new(),
        path_texture: None,
        shown_scatter: RefCell::new(None),
        wall_issue: None,
        overlaps: RefCell::new((None, Vec::new())),
        rng: Rng::new(seed),
        color: Color::from_hex(DEFAULT_COLOR),
        importing: false,
        exporting: false,
        autosave: AutosaveState::default(),
        autosave_seconds: 30,
        status,
        assets,
        grid,
        browse,
    }));

    if library_is_empty {
        state.borrow_mut().status = "Your asset library is empty: use “Import packs…” (Dungeondraft packs) or “Folder…” (images).".into();
    }
    files::connect(&ui, &state);
    import::connect(&ui, &state);
    edit::connect(&ui, &state);
    browse::connect(&ui, &state);
    export::connect(&ui, &state);
    fill::connect(&ui, &state);
    wall::connect(&ui, &state);
    door::connect(&ui, &state);
    light::connect(&ui, &state);
    note::connect(&ui, &state);
    terrain::connect(&ui, &state);
    layers::connect(&ui, &state);
    portal::connect(&ui, &state);
    stamp::connect(&ui, &state);
    path::connect(&ui, &state);
    input::connect(&ui, &state);
    render::connect(&ui, &state)?;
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
    let _autosave = autosave::start(&ui, &state);
    ui.run().map_err(|e| e.to_string())
}

/// Pushes document state into the UI and requests a redraw.
fn refresh(ui: &MainWindow, state: &State) {
    let editor = state.document.editor();
    ui.set_document_title(state.document.title().into());
    ui.set_can_undo(editor.undo_label().is_some());
    ui.set_can_redo(editor.redo_label().is_some());
    ui.set_status(state.status.clone().into());
    ui.set_importing(state.importing);
    ui.set_current_color(state.color.map(Color::to_hex).unwrap_or_default().into());
    ui.set_selected_asset(
        state
            .selected_asset
            .as_ref()
            .map(|h| h.as_str().to_string())
            .unwrap_or_default()
            .into(),
    );
    show_handles(ui, state);
    wall::show_outlines(ui, state);
    wall::show_overlaps(ui, state);
    terrain::show_brush(ui, state);
    layers::show_scatter(ui, state);
    path::show(ui, state);
    ui.set_wall_selected(state.selected_wall.is_some());
    ui.set_door_selected(state.selected_door.is_some());
    ui.set_grid_kind(match state.document.scene().grid.kind {
        GridKind::Square => 0,
        GridKind::HexRow => 1,
        GridKind::HexColumn => 2,
        GridKind::None => 3,
    });
    note::show(ui, state);
    terrain::show(ui, state);
    portal::show(ui, state);
    stamp::show(ui, state);
    layers::show(ui, state);
    edit::show_size(ui, state);
    light::show(ui, state);
    ui.set_darkness_index(edit::darkness_index(state.document.scene().darkness));
    ui.set_filter_summary(state.grid.filters().summary().into());
    let count = state.grid.count();
    ui.set_asset_count(format!("{count} asset{}", if count == 1 { "" } else { "s" }).into());
    ui.window().request_redraw();
}

/// Places the transform handles around the selection (screen coordinates).
fn show_handles(ui: &MainWindow, state: &State) {
    let (Some(camera), Some(bounds)) = (state.camera, state.selection_bounds()) else {
        ui.set_handles_visible(false);
        return;
    };
    let (min, max) = (
        camera.world_to_screen(bounds.min, state.map_size),
        camera.world_to_screen(bounds.max, state.map_size),
    );
    ui.set_handles_x(min.x as f32);
    ui.set_handles_y(min.y as f32);
    ui.set_handles_width((max.x - min.x) as f32);
    ui.set_handles_height((max.y - min.y) as f32);
    ui.set_handles_visible(true);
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
