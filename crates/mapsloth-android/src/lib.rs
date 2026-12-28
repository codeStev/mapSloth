//! MapSloth's Android composition root (ADR-0100): wires the session from
//! the app's directories and hands it to the Compose UI through UniFFI
//! (ADR-0101). The UI sends intents and reads view state from its main
//! thread; the map is drawn from the GL thread of its `GLSurfaceView`. The
//! session sits behind one lock, so both may call at any time.

mod device;
mod gl;
mod look;

use std::{
    path::Path,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

pub use device::{Device, DeviceError, FileError};
use device::{DeviceFiles, DeviceSecretStore};
use look::Look;
pub use look::{ThemeColors, ThemeRow};
use mapsloth_render::GlViewport;
use mapsloth_session::{
    Activity, ActivitySummary, Assets, CheckRow, CollectionView, Command, ConnView, Context,
    DARKNESS, DARKNESS_NAMES, Event, FilterRow, FrameInputs, GRIDS, ImportView, Intent,
    LAYER_KIND_NAMES, LAYER_KINDS, LayerRow, LevelFields, LevelRow, MapCard, ModRow, NoteMark,
    OpenLibrary, PALETTE, PackView, PackageView, PaletteRow, Pixels, PortalView, PrintForm,
    PrintPreview, PrintRow, RESOLUTIONS, Session, SessionPorts, Stamp, TargetLayer, ToolInfo,
    ToolPanel, ToolWheel, ViewContext, ViewSwitches, VttView,
    app::{
        AssetImages, AssetLibrary, AssetQuery, AssetSummary, IdGenerator, ImageCache, ImageState,
        LibraryLookup, SceneRepository, SelectionColor, Settings, SettingsStore, SnapMode,
        SnapSettings, Swatch, Viewport,
    },
    asset_locations, darkness_index,
    domain::{
        color::Color,
        door::DoorSound,
        geometry::{Point, Rect},
        scene::{ContentHash, GridKind, LayerKind},
    },
    map_cards, map_picture,
    plugin_api::{DoorSoundFiles, Handled, Shape},
    print_pieces, print_result_sizes, stamp_thumbnail,
};
use mapsloth_wiring::{Files, Roots, Wired, wire};

uniffi::setup_scaffolding!("mapsloth_android");
// The session's mirror of the domain's point (ADR-0101).
uniffi::use_remote_type!(mapsloth_session::Point);
uniffi::use_remote_type!(mapsloth_session::AssetSummary);
uniffi::use_remote_type!(mapsloth_session::SnapMode);
uniffi::use_remote_type!(mapsloth_session::Shape);
uniffi::use_remote_type!(mapsloth_session::SelectionColor);
uniffi::use_remote_type!(mapsloth_session::Color);
uniffi::use_remote_type!(mapsloth_session::LayerKind);
uniffi::use_remote_type!(mapsloth_session::GridKind);
uniffi::use_remote_type!(mapsloth_session::DoorSound);

/// How close (logical pixels) other objects' edges attract.
const SNAP_REACH: f64 = 10.0;
/// Memory for decoded asset images.
const IMAGE_CACHE_BYTES: usize = 256 << 20;
/// Where the app keeps MapSloth's files.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Dirs {
    /// Stamps and autosave copies.
    pub data: String,
    /// Settings.
    pub config: String,
    /// The asset library's index.
    pub assets: String,
    /// The user's own theme files (ADR-0112); may be missing.
    pub themes: String,
    /// The installed mods, where the user finds them.
    pub mods: String,
}

/// What the Rust side tells the app from any thread.
#[uniffi::export(with_foreign)]
pub trait Listener: Send + Sync {
    /// The session has news: send `Intent.Poll` from the main thread.
    fn changed(&self);
    /// Decoded images are ready: draw the map again.
    fn images_ready(&self);
}

/// Why MapSloth couldn't start.
#[derive(Debug, uniffi::Error)]
pub enum StartError {
    /// A file or the asset library couldn't be opened.
    Files {
        /// What went wrong.
        reason: String,
    },
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Files { reason } => f.write_str(reason),
        }
    }
}

impl std::error::Error for StartError {}

/// A door sound's audio, as the VTT plays it (Ogg Vorbis files).
#[derive(Debug, Clone, uniffi::Record)]
pub struct DoorSoundAudio {
    /// The door opening.
    pub open: Vec<u8>,
    /// The door closing.
    pub close: Vec<u8>,
}

/// Why a door sound can't be played.
#[derive(Debug, uniffi::Error)]
pub enum SoundError {
    /// There is no VTT to fetch it from.
    NoSource,
    /// The VTT didn't give it.
    Failed {
        /// What went wrong.
        reason: String,
    },
}

impl std::fmt::Display for SoundError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoSource => f.write_str("There is no VTT to fetch it from"),
            Self::Failed { reason } => f.write_str(reason),
        }
    }
}

impl std::error::Error for SoundError {}

/// Why a folder couldn't be listed.
#[derive(Debug, uniffi::Error)]
pub enum FolderError {
    /// Reading it failed.
    Unreadable {
        /// What went wrong.
        reason: String,
    },
}

impl std::fmt::Display for FolderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreadable { reason } => f.write_str(reason),
        }
    }
}

impl std::error::Error for FolderError {}

/// What an intent did.
#[derive(Debug, uniffi::Record)]
pub struct Dispatched {
    /// Whether the session used it (else the UI does what it does
    /// otherwise, e.g. a key the tool didn't take).
    pub handled: bool,
    /// What the session asks for or tells, in order.
    pub events: Vec<Event>,
}

/// The library for the sheet.
#[derive(Debug, Clone, uniffi::Record)]
pub struct LibraryView {
    /// The assets found for what the library is narrowed to.
    pub assets: Vec<AssetSummary>,
    /// Counts up with each new result.
    pub revision: u64,
    /// Counts up when the grid should show its top (a new search).
    pub top: u64,
    /// Only the active tool's kind of assets.
    pub for_tool: bool,
    /// Only the assets picked lately.
    pub recent: bool,
    /// Why it shows nothing: what it is narrowed to (empty: it shows some,
    /// or nothing narrows it).
    pub note: String,
    /// The picked asset's hash.
    pub picked: Option<String>,
    /// The browse filters in effect, in words (empty: none).
    pub filters: String,
    /// The browse tree's visible rows.
    pub browse: Vec<FilterRow>,
}

/// A place an asset is stored in (ADR-0095).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AssetFile {
    /// The pack's name.
    pub pack: String,
    /// The image, or the pack file it is in.
    pub file: String,
    /// Its path inside a pack file (empty: the file is the image).
    pub inside: String,
}

/// The inspector's File row: whose file it is, and where.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FileView {
    /// `File`, or the picked asset's name.
    pub title: String,
    /// Where it is stored (empty: the library lacks it).
    pub files: Vec<AssetFile>,
}

/// The library's Stamps tab.
#[derive(Debug, Clone, uniffi::Record)]
pub struct StampsView {
    /// The stamps the search finds, by name.
    pub shown: Vec<Stamp>,
    /// How many there are.
    pub total: u32,
}

/// The export dialog: what there is to choose, what the choice writes.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ExportView {
    /// The formats, by name.
    pub formats: Vec<String>,
    /// The formats for its images, by name.
    pub images: Vec<String>,
    /// The resolutions, in pixels per grid cell.
    pub resolutions: Vec<u32>,
    /// What gets written and what reaches the VTT, line by line.
    pub summary: Vec<String>,
    /// An export is running (another has to wait).
    pub running: bool,
}

/// What sending writes, for the send dialog.
#[derive(Debug, Clone, uniffi::Record)]
pub struct SendSummary {
    /// What gets sent and what reaches the VTT, line by line.
    pub lines: Vec<String>,
    /// How many things the checklist says need a look.
    pub issues: u32,
}

/// The levels and layers, as their panel shows them.
#[derive(Debug, Clone, uniffi::Record)]
pub struct LevelsView {
    /// Counts up when the lists or fields may show something else (also
    /// when an edit was refused: typed values are shown anew).
    pub revision: u64,
    /// The levels, top level first.
    pub levels: Vec<LevelRow>,
    /// The current level's fields.
    pub level: LevelFields,
    /// The current level's layers, top layer first.
    pub layers: Vec<LayerRow>,
    /// The layer new objects go on.
    pub layer: Option<TargetLayer>,
    /// Whether a layer can be removed (the last one can't).
    pub can_remove_layer: bool,
}

/// A role a layer can have.
#[derive(Debug, Clone, uniffi::Record)]
pub struct LayerRole {
    /// The role.
    pub kind: LayerKind,
    /// What it's called.
    pub name: String,
}

/// The map's settings.
#[derive(Debug, Clone, uniffi::Record)]
pub struct MapInfo {
    /// Its width in cells.
    pub width: u32,
    /// Its height in cells.
    pub height: u32,
    /// Its grid.
    pub grid: GridKind,
    /// Its darkness: an index into [`MapSloth::darkness_choices`].
    pub darkness: u32,
}

/// A grid a map can have.
#[derive(Debug, Clone, uniffi::Record)]
pub struct GridChoice {
    /// Its kind.
    pub kind: GridKind,
    /// What it's called.
    pub name: String,
}

/// A darkness a map can have.
#[derive(Debug, Clone, uniffi::Record)]
pub struct DarknessChoice {
    /// 0 daylight … 1 pitch dark.
    pub darkness: f64,
    /// What it's called.
    pub name: String,
}

/// "Ready for the VTT?" (ADR-0059).
#[derive(Debug, Clone, uniffi::Record)]
pub struct ChecklistView {
    /// What was checked, line by line.
    pub rows: Vec<CheckRow>,
    /// How many things need a look before exporting.
    pub issues: u32,
}

/// Wall check's findings on the current level (their marks come with
/// [`MapSloth::overlay`]).
#[derive(Debug, Clone, uniffi::Record)]
pub struct WallFindings {
    /// What there is, in words (empty: nothing).
    pub summary: String,
    /// Whether there are overlapping walls to fix.
    pub overlaps: bool,
}

/// A line of the legend (ADR-0072).
#[derive(Debug, Clone, uniffi::Record)]
pub struct LegendRow {
    /// A section's heading (no swatch).
    pub heading: bool,
    /// What it says.
    pub label: String,
    /// The mark's colour.
    pub color: Color,
    /// A thick bar (a door or window) rather than a line (a wall).
    pub bar: bool,
    /// Drawn faded (open or broken).
    pub faded: bool,
}

/// Print mode, as it shows (ADR-0093).
#[derive(Debug, Clone, uniffi::Record)]
pub struct PrintView {
    /// Print mode is on.
    pub active: bool,
    /// The preview is being made.
    pub busy: bool,
    /// The PDF is being written.
    pub saving: bool,
    /// The levels to choose from.
    pub rows: Vec<PrintRow>,
    /// The other map whose levels may be printed too.
    pub other_map: Option<String>,
    /// The newest preview.
    pub preview: Option<PrintPreview>,
    /// Why there is no preview (empty: there is one, or none yet).
    pub error: String,
}

/// Where `hash` is stored, for the UI.
fn asset_files(library: &dyn AssetLibrary, hash: &ContentHash) -> Vec<AssetFile> {
    asset_locations(library, hash)
        .into_iter()
        .map(|l| AssetFile {
            pack: l.pack_name,
            file: l.file.to_string_lossy().into_owned(),
            inside: l.inside.unwrap_or_default(),
        })
        .collect()
}

/// Where the settings' layout keeps the legend's switch, as the desktop.
const LEGEND: &str = "mapLegend";

/// Longest side of library thumbnails, in pixels (96 dp at 2×).
const THUMBNAIL_SIDE: u32 = 192;
/// The longer side of a map's picture on the start screen, in pixels.
const PICTURE_SIDE: u32 = 480;

/// One frame of the map, in the GL surface's pixels.
#[derive(Debug, Clone, Copy, uniffi::Record)]
pub struct Frame {
    /// The surface's width in pixels.
    pub width_px: i32,
    /// The surface's height in pixels.
    pub height_px: i32,
    /// Pixels per logical (density-independent) pixel.
    pub density: f64,
}

/// Everything behind the lock.
struct State {
    session: Session,
    ids: Box<dyn IdGenerator>,
    assets: Assets,
    viewport: GlViewport,
    /// Whether the viewport has a GL context.
    gl_ready: bool,
    /// The map area in logical pixels.
    view_size: Point,
    /// A problem of the bridge itself, for the status line.
    trouble: Option<String>,
    /// Grid snapping, as the app sets it.
    snap_mode: SnapMode,
    /// What the map shows, and snapping to objects.
    switches: ViewSwitches,
    /// Where the pointer was last (grid units): the vision preview looks
    /// from there.
    pointed_at: Option<Point>,
    /// How often the library's grid was to show its top.
    library_top: u64,
    /// The settings as loaded (fields Android doesn't use stay as they are).
    settings: Settings,
    /// Where they are kept.
    settings_store: Box<dyn SettingsStore>,
    /// The themes and the one shown (ADR-0112).
    look: Look,
    /// The map area's left edge in the window and its width, once placed.
    map_area: Option<(f64, f64)>,
    /// The view was fitted to the map area and nothing was done since: it
    /// is fitted again when the area changes, e.g. as the panel of the map
    /// open before goes.
    just_fitted: bool,
}

/// The open map and everything around it, for the Compose UI.
#[derive(uniffi::Object)]
pub struct MapSloth {
    state: Mutex<State>,
    /// Reads map folders without waiting for the session.
    repository: Arc<dyn SceneRepository>,
    /// The library and its images, for baking thumbnails without it.
    open_library: OpenLibrary,
    images: Arc<dyn AssetImages>,
}

impl MapSloth {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[uniffi::export]
impl MapSloth {
    /// Wires MapSloth with its files in `dirs`; `listener` hears about news
    /// from background work; `device` keeps secrets and says whom to trust.
    #[uniffi::constructor]
    pub fn new(
        dirs: Dirs,
        listener: Arc<dyn Listener>,
        device: Arc<dyn Device>,
    ) -> Result<Arc<Self>, StartError> {
        let (mut look, problems) = Look::new(Path::new(&dirs.themes));
        let dirs = mapsloth_wiring::Dirs {
            data: dirs.data.into(),
            config: dirs.config.into(),
            assets: dirs.assets.into(),
            mods: dirs.mods.into(),
        };
        let trusted = Arc::clone(&device);
        let roots: Roots = Arc::new(move || trusted.trusted_roots());
        let files = Files::with_remote(Arc::new(DeviceFiles(Arc::clone(&device))));
        let Wired {
            repository,
            mut ids,
            library,
            images,
            open_library,
            exporters,
            recovery,
            collections,
            packs,
            mods,
            settings: settings_store,
            importers,
            tools,
            prefabs,
            links,
            printer,
            packager,
        } = wire(&dirs, Some(roots), files).map_err(|reason| StartError::Files { reason })?;
        let cache = ImageCache::new(Arc::clone(&images), 2, IMAGE_CACHE_BYTES);
        let woken = Arc::clone(&listener);
        cache.set_wake(move || woken.images_ready());
        let changed = Arc::clone(&listener);
        let maps = Arc::clone(&repository);
        let (stamp_library, stamp_images) = (Arc::clone(&open_library), Arc::clone(&images));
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
                exporters,
                open_library,
                images,
                printer,
                packager,
                links,
                secrets: Arc::new(DeviceSecretStore(device)),
                services: Vec::new(),
                changed: Arc::new(move || changed.changed()),
            },
            ids.as_mut(),
        );
        // The user's settings (the session's share, and snapping); a file
        // that can't be read leaves the defaults (ADR-0063's settings).
        let settings = settings_store.load().unwrap_or_default();
        session.restore_settings(&settings);
        look.choose(&settings.theme);
        // A touch UI: tools and the session word their texts for it.
        session.set_touch(true);
        let snap_mode = SnapMode::ALL
            .get(settings.snap_mode as usize)
            .copied()
            .unwrap_or_default();
        let switches = ViewSwitches {
            light_preview: settings.light_preview,
            levels_below: settings.levels_below,
            vision_preview: false,
            editor_marks: true,
            legend: settings.layout.get(LEGEND).is_none_or(|v| v == "true"),
            wall_check: settings.wall_check,
            snap_objects: settings.snap_objects,
        };
        Ok(Arc::new(Self {
            state: Mutex::new(State {
                session,
                ids,
                assets: Assets::new(library, cache),
                viewport: GlViewport::default(),
                gl_ready: false,
                view_size: Point::new(1.0, 1.0),
                trouble: (!problems.is_empty()).then(|| problems.join("; ")),
                snap_mode,
                switches,
                pointed_at: None,
                library_top: 0,
                look,
                settings,
                settings_store,
                map_area: None,
                just_fitted: false,
            }),
            repository: maps,
            open_library: stamp_library,
            images: stamp_images,
        }))
    }

    /// Gives `intent` to the session; what it asks for comes back.
    pub fn send(&self, intent: Intent) -> Dispatched {
        let mut guard = self.state();
        let State {
            session,
            ids,
            assets,
            view_size,
            snap_mode,
            switches,
            pointed_at,
            just_fitted,
            ..
        } = &mut *guard;
        // Polling only takes in what came from the background.
        if !matches!(intent, Intent::Poll) {
            *just_fitted = false;
        }
        let zoom = session.camera().unwrap_or_default().zoom;
        // While brushing, the pointer is a brush, not a token.
        if let Intent::Pointer(input) = &intent
            && !session.active_tool().is_some_and(|t| t.is_brush)
        {
            *pointed_at = Some(
                session
                    .fitted_camera(*view_size)
                    .screen_to_world(input.screen, *view_size),
            );
        }
        let library = assets.library.borrow();
        let mut cx = Context {
            ids: ids.as_mut(),
            library: library.as_ref(),
            assets: &*assets,
            view_size: *view_size,
            snap: SnapSettings {
                mode: *snap_mode,
                objects: switches.snap_objects,
                threshold: SNAP_REACH / zoom,
            },
        };
        let handled = session.dispatch(intent, &mut cx) == Handled::Yes;
        drop(library);
        let mut events = Vec::new();
        while let Some(event) = session.next_event() {
            if matches!(event, Event::LibraryImported) {
                assets.forget_sizes();
            }
            events.push(event);
        }
        Dispatched { handled, events }
    }

    /// The maps in folder `dir`, last written first (any thread; reads
    /// every map, so not on the main thread).
    pub fn map_cards(&self, dir: String) -> Result<Vec<MapCard>, FolderError> {
        map_cards(self.repository.as_ref(), Path::new(&dir))
            .map_err(|reason| FolderError::Unreadable { reason })
    }

    /// A picture of the map in file `path` (any thread; bakes it, so not
    /// on the main thread). The session stays free meanwhile.
    pub fn map_picture(&self, path: String) -> Option<Pixels> {
        let library = (self.open_library)().ok()?;
        let lookup = LibraryLookup::new(library.as_ref());
        let image = map_picture(
            self.repository.as_ref(),
            Path::new(&path),
            &lookup,
            self.images.as_ref(),
            PICTURE_SIDE,
        )?;
        Some(Pixels {
            width: image.width,
            height: image.height,
            rgba: image.rgba,
        })
    }

    /// The audio of door sound `sound`, fetched from the world sent to last
    /// (ADR-0086; any thread, not the main one: it waits for the network).
    /// The session stays free meanwhile.
    pub fn door_sound(&self, sound: DoorSound) -> Result<DoorSoundAudio, SoundError> {
        let source = self.state().session.vtt_sound_source();
        let (link, connection, world) = source.ok_or(SoundError::NoSource)?;
        let DoorSoundFiles { open, close } =
            link.door_sound(&connection, &world, sound)
                .map_err(|e| SoundError::Failed {
                    reason: e.to_string(),
                })?;
        Ok(DoorSoundAudio { open, close })
    }

    /// The status line, if the session has a new one.
    pub fn take_status(&self) -> Option<String> {
        let mut state = self.state();
        state.trouble.take().or_else(|| state.session.take_status())
    }

    /// The map's title: its name, with `*` while it has unsaved changes.
    pub fn title(&self) -> String {
        self.state().session.document().title()
    }

    /// The open map's file; `None` if it was never saved.
    pub fn open_path(&self) -> Option<String> {
        let state = self.state();
        let path = state.session.document().path()?;
        Some(path.display().to_string())
    }

    /// The library as the session narrowed it (ADR-0098): the assets
    /// found, the toggles, the picked asset.
    pub fn library(&self) -> LibraryView {
        let mut state = self.state();
        if state.session.take_scroll_to_top() {
            state.library_top += 1;
        }
        let s = &state.session;
        LibraryView {
            assets: s.assets_shown().to_vec(),
            revision: s.assets_revision(),
            top: state.library_top,
            for_tool: s.library_for_tool(),
            recent: s.library_recent(),
            note: s.library_note(),
            picked: s.picked_asset().map(|h| h.as_str().to_string()),
            filters: s.filters().summary(),
            browse: s.filter_rows(),
        }
    }

    /// The import running, or how the last one went.
    pub fn import_view(&self) -> Option<ImportView> {
        self.state().session.import_view().cloned()
    }

    /// The saved stamps, as the Stamps tab shows them.
    pub fn stamps(&self) -> StampsView {
        let state = self.state();
        StampsView {
            shown: state.session.stamps_shown().into_iter().cloned().collect(),
            total: state.session.stamp_total() as u32,
        }
    }

    /// A stamp's thumbnail (any thread; bakes it, so not on the main
    /// thread). The session stays free meanwhile.
    pub fn stamp_thumbnail(&self, key: String) -> Option<Pixels> {
        let scene = self.state().session.stamp_scene(&key).cloned()?;
        let library = (self.open_library)().ok()?;
        let lookup = LibraryLookup::new(library.as_ref());
        let side = f64::from(THUMBNAIL_SIDE);
        let image = stamp_thumbnail(&scene, &lookup, self.images.as_ref(), side)?;
        Some(Pixels {
            width: image.width,
            height: image.height,
            rgba: image.rgba,
        })
    }

    /// The export dialog for format `format` at `ppc` pixels per cell
    /// (ADR-0027).
    pub fn export_view(&self, format: u32, ppc: u32) -> ExportView {
        let state = self.state();
        let library = state.assets.library.borrow();
        let summary = state
            .session
            .export_summary(format as usize, ppc, library.as_ref());
        ExportView {
            formats: state.session.export_formats(),
            images: state.session.export_images(),
            resolutions: RESOLUTIONS.to_vec(),
            summary: summary.map(|(lines, _)| lines).unwrap_or_default(),
            running: state.session.exporting(),
        }
    }

    /// What exporting all maps of the collection at `ppc` pixels per cell
    /// writes; `None` without a collection.
    pub fn package_view(&self, ppc: u32) -> Option<PackageView> {
        self.state().session.package_view(ppc)
    }

    /// What sending to target `target` (0 is a file) at `ppc` pixels per
    /// cell takes along; `None` for a file.
    pub fn send_summary(&self, target: u32, ppc: u32) -> Option<SendSummary> {
        let state = self.state();
        let link = state.session.vtt_exporter(target as usize)?;
        let library = state.assets.library.borrow();
        let (lines, issues) = state
            .session
            .summary_for(link.exporter(), ppc, library.as_ref());
        Some(SendSummary {
            lines,
            issues: u32::try_from(issues).unwrap_or(u32::MAX),
        })
    }

    /// Where the asset is stored (ADR-0095).
    pub fn asset_files(&self, hash: String) -> Vec<AssetFile> {
        let Some(hash) = ContentHash::parse(&hash) else {
            return Vec::new();
        };
        let state = self.state();
        let library = state.assets.library.borrow();
        asset_files(library.as_ref(), &hash)
    }

    /// The inspector's File row: the selected objects' asset, or the one
    /// being placed.
    pub fn file_view(&self) -> Option<FileView> {
        let state = self.state();
        let row = state.session.file_row()?;
        let library = state.assets.library.borrow();
        Some(FileView {
            title: state.session.file_row_title(&row, library.as_ref()),
            files: asset_files(library.as_ref(), row.asset()),
        })
    }

    /// Whether there are no assets at all yet.
    pub fn library_empty(&self) -> bool {
        let state = self.state();
        let library = state.assets.library.borrow();
        library.count(&AssetQuery::default()).unwrap_or(0) == 0
    }

    /// What the UI keeps under `key` in the settings' layout (the keys the
    /// desktop uses too, where both have the thing).
    pub fn layout_value(&self, key: String) -> Option<String> {
        self.state().settings.layout.get(&key).cloned()
    }

    /// Keeps `value` under `key`; stored with the settings.
    pub fn set_layout_value(&self, key: String, value: String) {
        self.state().settings.layout.insert(key, value);
    }

    /// Whether an export is running.
    pub fn exporting(&self) -> bool {
        self.state().session.exporting()
    }

    /// The export resolution set last (an index into
    /// [`ExportView::resolutions`]).
    pub fn export_resolution(&self) -> u32 {
        self.state().settings.export_resolution
    }

    /// The export resolution from now on (kept with the settings).
    pub fn set_export_resolution(&self, index: u32) {
        self.state().settings.export_resolution = index;
    }

    /// The image format of file exports set last (an index into
    /// [`ExportView::images`]).
    pub fn export_images(&self) -> u32 {
        self.state().settings.export_images
    }

    /// The image format from now on (kept with the settings).
    pub fn set_export_images(&self, index: u32) {
        self.state().settings.export_images = index;
    }

    /// The levels and the current level's layers (ADR-0032, ADR-0043).
    pub fn levels(&self) -> LevelsView {
        let state = self.state();
        let s = &state.session;
        LevelsView {
            revision: s.levels_revision(),
            levels: s.level_rows(),
            level: s.level_fields(),
            layers: s.layer_rows(),
            layer: s.target_layer(),
            can_remove_layer: s.can_remove_layer(),
        }
    }

    /// The pack being built (ADR-0131).
    pub fn pack(&self) -> Option<PackView> {
        self.state().session.pack_view().cloned()
    }

    /// What runs in the background and how it went, the newest first
    /// (ADR-0137).
    pub fn activities(&self) -> Vec<Activity> {
        self.state().session.activities()
    }

    /// The line in the top bar.
    pub fn activity_summary(&self) -> Option<ActivitySummary> {
        self.state().session.activity_summary()
    }

    /// Counts up with every change of the activities.
    pub fn activities_revision(&self) -> u64 {
        self.state().session.activities_revision()
    }

    /// The installed mods (ADR-0134).
    pub fn mods(&self) -> Vec<ModRow> {
        self.state().session.mods()
    }

    /// The folder the installed mods are kept in.
    pub fn mods_folder(&self) -> String {
        self.state().session.mods_folder()
    }

    /// Counts up whenever the mods, and with them the tools, may have
    /// changed.
    pub fn mods_revision(&self) -> u64 {
        self.state().session.mods_revision()
    }

    /// The first image picked in the pack builder.
    pub fn pack_picture(&self) -> Option<Pixels> {
        let state = self.state();
        let image = &state.session.pack_picture()?.0;
        Some(Pixels {
            width: image.width,
            height: image.height,
            rgba: image.rgba.clone(),
        })
    }

    /// The open map collection (ADR-0119).
    pub fn collection(&self) -> Option<CollectionView> {
        self.state().session.collection_view()
    }

    /// The roles a layer can have; [`TargetLayer::kind`] counts them.
    pub fn layer_roles(&self) -> Vec<LayerRole> {
        LAYER_KINDS
            .iter()
            .zip(LAYER_KIND_NAMES)
            .map(|(&kind, name)| LayerRole {
                kind,
                name: name.into(),
            })
            .collect()
    }

    /// An asset's thumbnail, if decoded; else it is decoded in the
    /// background and [`Listener::images_ready`] says when.
    pub fn thumbnail(&self, hash: String) -> Option<Pixels> {
        let hash = ContentHash::parse(&hash)?;
        let state = self.state();
        let mut images = state.assets.images.borrow_mut();
        // Takes in what the decoder finished since (its wake said so).
        images.poll();
        let image = images.get(&hash, THUMBNAIL_SIDE);
        match image {
            ImageState::Ready(decoded) => Some(Pixels {
                width: decoded.width,
                height: decoded.height,
                rgba: decoded.rgba.clone(),
            }),
            _ => None,
        }
    }

    /// The palette colour new colourable objects get (`None`: assets' own).
    pub fn color(&self) -> Option<Color> {
        self.state().session.color()
    }

    /// What picking a colour does now ("A colour is for new objects", …).
    pub fn palette_hint(&self) -> String {
        self.look(|session, view| session.palette_hint(view))
    }

    /// The selected objects' colour, for the inspector's Colour row.
    pub fn selection_color(&self) -> SelectionColor {
        self.look(|session, view| session.selection_color(view))
    }

    /// The palette's swatches (hex), as both UIs show them.
    pub fn palette(&self) -> Vec<String> {
        PALETTE.iter().map(|c| (*c).to_string()).collect()
    }

    /// The tools, in the order the rail shows them.
    pub fn tools(&self) -> Vec<ToolInfo> {
        self.state().session.tools()
    }

    /// The tool wheel, while it is open (ADR-0105).
    pub fn tool_wheel(&self) -> Option<ToolWheel> {
        self.state().session.tool_wheel()
    }

    /// Whether the active tool is drawing something (Done, Undo point and
    /// Cancel show while it is).
    pub fn drafting(&self) -> bool {
        self.state().session.drafting()
    }

    /// The tool in use, if any.
    pub fn active_tool(&self) -> Option<ToolInfo> {
        self.state().session.active_tool()
    }

    /// The panel to show: the active tool's settings, or the inspector of
    /// the selected element (ADR-0036, ADR-0055).
    pub fn panel(&self) -> Option<ToolPanel> {
        self.look(|session, view| session.panel(view))
    }

    /// The active tool's overlay on the map, in the map area's logical
    /// pixels (the placement preview, drafts, brush rings, handles).
    pub fn overlay(&self) -> Vec<Shape> {
        let wall_check = self.state().switches.wall_check;
        self.look(|session, view| session.screen_overlay(view, wall_check))
    }

    /// The notes' markers (none while their marks are off), in the map
    /// area's logical pixels.
    pub fn notes(&self) -> Vec<NoteMark> {
        let mut notes = {
            let state = self.state();
            state.session.note_marks(state.switches.editor_marks)
        };
        self.look(|session, view| {
            let camera = session.camera().unwrap_or_default();
            for note in &mut notes {
                note.at = camera.world_to_screen(note.at, view.view_size);
            }
        });
        notes
    }

    /// The portals on the map (none while their marks are off), in the map
    /// area's logical pixels, and the selected one's link.
    pub fn portals(&self) -> PortalView {
        let shown = {
            let state = self.state();
            let marks = state.switches.editor_marks;
            state.session.portals_shown(marks)
        };
        self.look(|session, view| {
            let mut portals = session.portal_view();
            if !shown {
                portals.markers.clear();
                portals.links.clear();
            }
            let camera = session.camera().unwrap_or_default();
            let screen = |p| camera.world_to_screen(p, view.view_size);
            for marker in &mut portals.markers {
                marker.rect = Rect {
                    min: screen(marker.rect.min),
                    max: screen(marker.rect.max),
                };
            }
            for link in &mut portals.links {
                link.from = screen(link.from);
                link.to = screen(link.to);
            }
            portals
        })
    }

    /// The command registry (the app bar's undo and redo, the menu): what
    /// can run now.
    pub fn commands(&self) -> Vec<Command> {
        let state = self.state();
        state.session.commands(&state.switches)
    }

    /// What the command palette found, best first.
    pub fn palette_rows(&self) -> Vec<PaletteRow> {
        self.state().session.palette_rows()
    }

    /// Counts up whenever [`Self::palette_rows`] change.
    pub fn palette_revision(&self) -> u64 {
        self.state().session.palette_revision()
    }

    /// Where grid point (`x`, `y`) is on the map view, in logical pixels.
    pub fn screen_point(&self, x: f64, y: f64) -> Point {
        let mut guard = self.state();
        let state = &mut *guard;
        state
            .session
            .world_to_screen(Point::new(x, y), state.view_size)
    }

    /// Grid snapping from now on (ADR-0097: the map corner's switch, no
    /// Ctrl on a tablet).
    pub fn set_snap_mode(&self, mode: SnapMode) {
        self.state().snap_mode = mode;
    }

    /// The themes to choose from, "Follow the system" first.
    pub fn themes(&self) -> Vec<ThemeRow> {
        self.state().look.rows()
    }

    /// The theme shown; `system_dark` is the system's mode, for
    /// "Follow the system".
    pub fn theme(&self, system_dark: bool) -> ThemeColors {
        self.state().look.show(system_dark)
    }

    /// Shows the theme `id` (or `system`) from now on (kept with the
    /// settings).
    pub fn choose_theme(&self, id: String) {
        let mut state = self.state();
        state.look.choose(&id);
        state.settings.theme = state.look.choice().to_string();
        state.trouble = state.look.hard_to_read();
    }

    /// What the map shows, and snapping to objects.
    pub fn switches(&self) -> ViewSwitches {
        self.state().switches
    }

    /// Shows this from now on (kept with the settings).
    pub fn set_switches(&self, switches: ViewSwitches) {
        self.state().switches = switches;
    }

    /// The map's size, grid and darkness.
    pub fn map_info(&self) -> MapInfo {
        let state = self.state();
        let scene = state.session.document().scene();
        MapInfo {
            width: scene.size.x.round() as u32,
            height: scene.size.y.round() as u32,
            grid: scene.grid.kind,
            darkness: darkness_index(scene.darkness) as u32,
        }
    }

    /// The grids a map can have, in menu order.
    pub fn grid_choices(&self) -> Vec<GridChoice> {
        GRIDS
            .iter()
            .map(|&(kind, name)| GridChoice {
                kind,
                name: name.into(),
            })
            .collect()
    }

    /// The darknesses a map can have, in menu order.
    pub fn darkness_choices(&self) -> Vec<DarknessChoice> {
        DARKNESS
            .iter()
            .zip(DARKNESS_NAMES)
            .map(|(&darkness, name)| DarknessChoice {
                darkness,
                name: name.into(),
            })
            .collect()
    }

    /// The checklist, as `Intent.Check` left it.
    pub fn checklist(&self) -> ChecklistView {
        let state = self.state();
        ChecklistView {
            rows: state.session.checklist().to_vec(),
            issues: u32::try_from(state.session.checklist_issues()).unwrap_or(u32::MAX),
        }
    }

    /// Wall check's findings, while it's switched on and found something.
    pub fn wall_findings(&self) -> Option<WallFindings> {
        let state = self.state();
        if !state.switches.wall_check {
            return None;
        }
        let found = state.session.wall_issues();
        (!found.summary.is_empty()).then_some(WallFindings {
            summary: found.summary,
            overlaps: !found.overlaps.is_empty(),
        })
    }

    /// Counts up whenever what [`MapSloth::vtt_view`] or
    /// [`MapSloth::conn_view`] say changes.
    pub fn vtt_revision(&self) -> u64 {
        self.state().session.vtt_revision()
    }

    /// What sending to a VTT shows.
    pub fn vtt_view(&self) -> VttView {
        self.state().session.vtt_view()
    }

    /// What *VTT connections* shows.
    pub fn conn_view(&self) -> ConnView {
        self.state().session.conn_view()
    }

    /// Counts up whenever what [`MapSloth::print_view`] says changes.
    pub fn print_revision(&self) -> u64 {
        self.state().session.print_revision()
    }

    /// What print mode shows.
    pub fn print_view(&self) -> PrintView {
        let state = self.state();
        let session = &state.session;
        let (preview, error) = match session.print_preview() {
            Some(Ok(p)) => (Some(p.clone()), String::new()),
            Some(Err(e)) => (None, e.clone()),
            None => (None, String::new()),
        };
        PrintView {
            active: session.print_active(),
            busy: session.print_busy(),
            saving: session.print_saving(),
            rows: session.print_rows(),
            other_map: session.print_other_map().map(Into::into),
            preview,
            error,
        }
    }

    /// The print settings, as chosen last.
    pub fn print_form(&self) -> PrintForm {
        self.state().session.print_form().clone()
    }

    /// The poster sizes to choose from.
    pub fn print_posters(&self) -> Vec<String> {
        let mut sizes = vec!["Suggested".to_string()];
        sizes.extend(print_result_sizes());
        sizes.push("Custom".into());
        sizes
    }

    /// The printer's paper sizes to choose from.
    pub fn print_papers(&self) -> Vec<String> {
        let mut sizes = print_pieces();
        sizes.push("Custom".into());
        sizes
    }

    /// The legend for the current level (empty: switched off, or nothing
    /// marked).
    pub fn legend(&self) -> Vec<LegendRow> {
        let state = self.state();
        if !state.switches.legend || !state.session.marks(state.switches.editor_marks).walls {
            return Vec::new();
        }
        let mut rows = Vec::new();
        for section in state.session.legend() {
            rows.push(LegendRow {
                heading: true,
                label: section.heading.into(),
                color: Color::rgb(0, 0, 0),
                bar: false,
                faded: false,
            });
            rows.extend(section.entries.into_iter().map(|e| LegendRow {
                heading: false,
                label: e.label,
                color: e.color,
                bar: e.swatch == Swatch::Bar,
                faded: e.faded,
            }));
        }
        rows
    }

    /// Grid snapping as the settings left it.
    pub fn snap_mode(&self) -> SnapMode {
        self.state().snap_mode
    }

    /// How often unsaved changes go to recovery copies (ADR-0029).
    pub fn autosave_seconds(&self) -> u32 {
        self.state().settings.autosave_seconds
    }

    /// Stores the user's settings (when the app goes to the background):
    /// snapping and the session's share; a failure only shows in the
    /// status line.
    pub fn save_settings(&self) {
        let mut guard = self.state();
        let state = &mut *guard;
        let mut settings = state.settings.clone();
        settings.snap_mode = SnapMode::ALL
            .iter()
            .position(|m| *m == state.snap_mode)
            .unwrap_or(1) as u32;
        let shown = state.switches;
        settings.snap_objects = shown.snap_objects;
        settings.light_preview = shown.light_preview;
        settings.levels_below = shown.levels_below;
        settings.wall_check = shown.wall_check;
        settings
            .layout
            .insert(LEGEND.into(), shown.legend.to_string());
        state.session.store_settings(&mut settings);
        let settings = settings.sanitized();
        if let Err(e) = state.settings_store.save(&settings) {
            state.trouble = Some(format!("Could not save the settings: {e}"));
        }
        state.settings = settings;
    }

    /// The map area is `width` × `height` logical pixels now, its left
    /// edge `left` from the window's: when a panel opened or closed beside
    /// it, the view moves with it so the map stays where it is on screen
    /// (`Session::map_area_moved`, as on the desktop). A map nothing was
    /// done with yet is fitted into the new area instead.
    pub fn place(&self, left: f64, width: f64, height: f64) {
        let mut guard = self.state();
        let state = &mut *guard;
        let (width, height) = (width.max(1.0), height.max(1.0));
        // Compared with where it was placed last, not with the size drawing
        // set (the GL surface's, a fraction of a pixel off): only a panel
        // coming or going moves the view.
        if let Some((old_left, old_width)) = state.map_area
            && ((old_left - left).abs() > 0.5 || (old_width - width).abs() > 0.5)
        {
            if state.just_fitted {
                *state.session.camera_mut() = None;
            } else {
                state
                    .session
                    .map_area_moved(old_left, old_width, left, width);
            }
        }
        state.map_area = Some((left, width));
        state.view_size = Point::new(width, height);
    }

    /// The map area is `width` × `height` logical pixels now (where it is
    /// unknown: the map isn't kept in place).
    pub fn resize(&self, width: f64, height: f64) {
        self.state().view_size = Point::new(width.max(1.0), height.max(1.0));
    }

    /// Draws the map (GL thread, its context current); `true` if it should
    /// be drawn again soon.
    pub fn draw(&self, frame: Frame) -> bool {
        let mut guard = self.state();
        let state = &mut *guard;
        // Takes in the images the decoder finished (its wake asked for
        // this frame), so they are drawn instead of placeholders.
        state.assets.images.borrow_mut().poll();
        if !state.gl_ready {
            if let Err(e) = state.viewport.init(&gl::proc_address) {
                state.trouble = Some(format!("Could not set up the map renderer: {e}"));
                return false;
            }
            state.gl_ready = true;
        }
        let density = frame.density.max(0.1);
        let view_size = Point::new(
            f64::from(frame.width_px.max(1)) / density,
            f64::from(frame.height_px.max(1)) / density,
        );
        state.view_size = view_size;
        let shown = state.switches;
        let inputs = FrameInputs {
            rect_px: [0, 0, frame.width_px, frame.height_px],
            view_size,
            light_preview: shown.light_preview,
            marks: state.session.marks(shown.editor_marks),
            vision_from: state.pointed_at.filter(|_| shown.vision_preview),
            levels_below: shown.levels_below,
            backdrop: state.look.backdrop(),
        };
        state
            .session
            .draw(&mut state.viewport, inputs, &state.assets)
    }

    /// The GL context is gone (the surface was destroyed): the next frame
    /// sets the renderer up again.
    pub fn gl_lost(&self) {
        let mut state = self.state();
        if state.gl_ready {
            state.viewport.release();
            state.gl_ready = false;
        }
    }
}

impl MapSloth {
    /// Runs `f` with what the tools see: the view fitted now if no frame
    /// was drawn yet, once the map area's size is known (not the
    /// placeholder before it is laid out, which would fit the map into a
    /// dot).
    fn look<R>(&self, f: impl FnOnce(&Session, &ViewContext) -> R) -> R {
        let mut guard = self.state();
        let size = guard.view_size;
        if size.x > 1.0 && size.y > 1.0 && guard.session.camera().is_none() {
            guard.session.fitted_camera(size);
            guard.just_fitted = true;
        }
        let zoom = guard.session.camera().unwrap_or_default().zoom;
        let view = ViewContext {
            assets: &guard.assets,
            view_size: guard.view_size,
            snap: SnapSettings {
                mode: guard.snap_mode,
                objects: guard.switches.snap_objects,
                threshold: SNAP_REACH / zoom,
            },
        };
        f(&guard.session, &view)
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::BTreeMap,
        sync::atomic::{AtomicUsize, Ordering},
        thread,
        time::Duration,
    };

    use mapsloth_session::{
        Answer, ConnForm, PathRequest, PointerInput,
        plugin_api::{PointerKind, PointerPhase, Style, Widget},
    };

    use super::*;

    #[derive(Default)]
    struct Count {
        changed: AtomicUsize,
    }

    impl Listener for Count {
        fn changed(&self) {
            self.changed.fetch_add(1, Ordering::SeqCst);
        }
        fn images_ready(&self) {}
    }

    /// A device that keeps secrets in memory.
    #[derive(Default)]
    struct Safe(Mutex<BTreeMap<String, String>>);

    impl Device for Safe {
        fn secret(&self, name: String) -> Result<Option<String>, DeviceError> {
            Ok(self.0.lock().unwrap().get(&name).cloned())
        }
        fn keep_secret(&self, name: String, value: String) -> Result<(), DeviceError> {
            self.0.lock().unwrap().insert(name, value);
            Ok(())
        }
        fn forget_secret(&self, name: String) -> Result<(), DeviceError> {
            self.0.lock().unwrap().remove(&name);
            Ok(())
        }
        fn trusted_roots(&self) -> Vec<Vec<u8>> {
            Vec::new()
        }
        fn file_size(&self, _: String) -> Result<u64, FileError> {
            Err(FileError::Missing)
        }
        fn read_file(&self, _: String, _: u64, _: u32) -> Result<Vec<u8>, FileError> {
            Err(FileError::Missing)
        }
    }

    fn start(root: &std::path::Path) -> Arc<MapSloth> {
        let dir = |name: &str| root.join(name).to_string_lossy().into_owned();
        let dirs = Dirs {
            data: dir("data"),
            config: dir("config"),
            assets: dir("data/assets"),
            themes: dir("themes"),
            mods: dir("mods"),
        };
        MapSloth::new(dirs, Arc::new(Count::default()), Arc::new(Safe::default())).unwrap()
    }

    #[test]
    fn a_new_map_is_saved_where_the_app_says() {
        let root = tempfile::tempdir().unwrap();
        let app = start(root.path());
        assert_eq!(app.title(), "Untitled map");
        let done = app.send(Intent::NewMap(Point::new(12.0, 8.0)));
        assert!(done.events.is_empty(), "nothing to ask: {:?}", done.events);
        let asked = app.send(Intent::SaveMapAs).events;
        let [Event::AskPath(PathRequest::Save { suggested, .. })] = asked.as_slice() else {
            panic!("asks where to save: {asked:?}");
        };
        assert!(suggested.ends_with(".slothmap"), "{suggested}");
        let path = root.path().join("hall.slothmap");
        app.send(Intent::Answer(Answer::Path(Some(path.clone()))));
        assert!(path.is_file());
        assert_eq!(app.title(), "hall");
        let cards = app
            .map_cards(root.path().to_string_lossy().into_owned())
            .unwrap();
        assert_eq!(cards.len(), 1);
        assert_eq!(
            (cards[0].name.as_str(), cards[0].meta.as_str()),
            ("hall", "1 level")
        );
        assert!(app.take_status().is_some_and(|s| s.starts_with("Saved")));
        assert_eq!(app.take_status(), None);
    }

    #[test]
    fn a_connection_s_key_is_kept_by_the_device() {
        let root = tempfile::tempdir().unwrap();
        let app = start(root.path());
        app.send(Intent::ConnOpened);
        app.send(Intent::ConnAdd(ConnForm::default()));
        let form = ConnForm {
            name: "Home".into(),
            url: "http://localhost:3010".into(),
            key: "typed".into(),
            smaller: false,
        };
        let events = app.send(Intent::ConnApply(form)).events;
        assert!(events.contains(&Event::ConnKeyTaken), "{events:?}");
        assert_eq!(app.conn_view().kept, "Encrypted on this device");
        assert_eq!(app.vtt_view().targets, ["File", "Home"]);
        app.send(Intent::ConnForgetKey);
        assert_eq!(app.conn_view().kept, "");
    }

    #[test]
    fn door_sounds_need_a_vtt() {
        let root = tempfile::tempdir().unwrap();
        let app = start(root.path());
        assert!(matches!(
            app.door_sound(DoorSound::Jail),
            Err(SoundError::NoSource)
        ));
    }

    #[test]
    fn a_new_search_shows_the_library_from_the_top() {
        let root = tempfile::tempdir().unwrap();
        let app = start(root.path());
        app.send(Intent::SearchAssets("crate".into()));
        // Searching runs in the background.
        for _ in 0..200 {
            app.send(Intent::Poll);
            if app.library().top > 0 {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let top = app.library().top;
        assert!(top > 0);
        assert_eq!(app.library().top, top, "only once per search");
    }

    #[test]
    fn view_switches_are_kept_with_the_settings() {
        let root = tempfile::tempdir().unwrap();
        let app = start(root.path());
        let before = app.switches();
        let flipped = ViewSwitches {
            light_preview: !before.light_preview,
            legend: !before.legend,
            wall_check: !before.wall_check,
            snap_objects: !before.snap_objects,
            ..before
        };
        app.set_switches(flipped);
        app.set_layout_value("libraryTab".into(), "stamps".into());
        app.send(Intent::LibraryForTool(true));
        app.save_settings();
        drop(app);
        let app = start(root.path());
        let again = app.switches();
        assert_eq!(
            app.layout_value("libraryTab".into()).as_deref(),
            Some("stamps")
        );
        assert!(app.library().for_tool);
        assert_eq!(
            (again.light_preview, again.legend, again.wall_check),
            (flipped.light_preview, flipped.legend, flipped.wall_check)
        );
        assert_eq!(again.snap_objects, flipped.snap_objects);
    }

    #[test]
    fn a_wall_in_the_making_is_in_the_overlay_on_the_screen() {
        let root = tempfile::tempdir().unwrap();
        let app = start(root.path());
        app.resize(800.0, 600.0);
        app.send(Intent::SelectTool("mapsloth.wall".into()));
        assert!(app.overlay().is_empty(), "nothing drawn yet");
        let (a, b) = (app.screen_point(2.0, 2.0), app.screen_point(8.0, 2.0));
        for screen in [a, b] {
            for phase in [PointerPhase::Press, PointerPhase::Release] {
                app.send(Intent::Pointer(PointerInput {
                    phase,
                    screen,
                    shift: false,
                    ctrl: false,
                    pressure: None,
                    kind: PointerKind::Touch,
                }));
            }
        }
        let overlay = app.overlay();
        let dots: Vec<Point> = overlay
            .iter()
            .filter_map(|s| match s {
                Shape::Dots { points, .. } => Some(points.clone()),
                _ => None,
            })
            .flatten()
            .collect();
        let near = |p: &Point, q: Point| p.distance(q) < 0.5;
        assert!(
            dots.iter().any(|p| near(p, a)) && dots.iter().any(|p| near(p, b)),
            "{overlay:?}"
        );
        assert!(
            overlay
                .iter()
                .any(|s| matches!(s, Shape::Line { points, .. } if points.len() >= 2)),
            "the draft line: {overlay:?}"
        );
        // Finished (the last point again), then picked with the Select
        // tool: its outline is a highlight under the tool's overlay.
        let tap = |screen: Point| {
            for phase in [PointerPhase::Press, PointerPhase::Release] {
                app.send(Intent::Pointer(PointerInput {
                    phase,
                    screen,
                    shift: false,
                    ctrl: false,
                    pressure: None,
                    kind: PointerKind::Touch,
                }));
            }
        };
        tap(b);
        app.send(Intent::SelectTool("mapsloth.select".into()));
        tap(app.screen_point(5.0, 2.0));
        let overlay = app.overlay();
        let highlighted = overlay.iter().any(|s| {
            matches!(s, Shape::Line { style: Style::Highlight, points, .. }
                if points.iter().any(|p| near(p, a)))
        });
        assert!(highlighted, "the selected wall's outline: {overlay:?}");
    }

    #[test]
    fn the_rail_s_tools_draw_where_the_screen_points_say() {
        let root = tempfile::tempdir().unwrap();
        let app = start(root.path());
        app.resize(800.0, 600.0);
        let tools = app.tools();
        assert!(
            tools
                .iter()
                .any(|t| t.id == "mapsloth.wall" && !t.icon.is_empty())
        );
        let enabled = |id: &str| app.commands().iter().any(|c| c.id == id && c.enabled);
        assert!(!enabled("undo"), "nothing to undo yet");
        app.send(Intent::SelectTool("mapsloth.wall".into()));
        assert_eq!(
            app.active_tool().map(|t| t.id),
            Some("mapsloth.wall".into())
        );
        let panel = app.panel().expect("the wall tool's panel");
        assert!(!panel.inspects);
        let has_use = panel
            .panel
            .widgets
            .iter()
            .any(|w| matches!(w, Widget::Button { id, .. } if id == "use"));
        assert!(has_use, "{:?}", panel.panel.widgets);
        for (x, y) in [(2.0, 2.0), (8.0, 2.0), (8.0, 2.0)] {
            let screen = app.screen_point(x, y);
            for phase in [PointerPhase::Press, PointerPhase::Release] {
                app.send(Intent::Pointer(PointerInput {
                    phase,
                    screen,
                    shift: false,
                    ctrl: false,
                    pressure: None,
                    kind: PointerKind::Touch,
                }));
            }
        }
        assert!(!app.drafting(), "the last point again finished the wall");
        assert!(enabled("undo"), "the wall can be taken back");
        assert!(app.title().ends_with('*'));
    }

    #[test]
    fn unusable_directories_say_why() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("file");
        std::fs::write(&file, b"x").unwrap();
        let dirs = Dirs {
            data: root.path().to_string_lossy().into_owned(),
            config: root.path().to_string_lossy().into_owned(),
            assets: file.join("assets").to_string_lossy().into_owned(),
            themes: String::new(),
            mods: String::new(),
        };
        let Err(StartError::Files { reason }) =
            MapSloth::new(dirs, Arc::new(Count::default()), Arc::new(Safe::default()))
        else {
            panic!("starts without a library");
        };
        assert!(reason.starts_with("asset library at"), "{reason}");
    }

    #[test]
    fn an_untouched_map_is_fitted_again_when_a_panel_goes() {
        let root = tempfile::tempdir().unwrap();
        let app = start(root.path());
        let zoom = || {
            app.overlay();
            app.state().session.camera().unwrap().zoom
        };
        app.place(0.0, 400.0, 600.0);
        app.send(Intent::FitView);
        let small = zoom();
        app.send(Intent::Poll);
        app.place(0.0, 800.0, 600.0);
        let large = zoom();
        assert!(large > small * 1.5, "{small} to {large}");
        app.send(Intent::SelectTool("mapsloth.wall".into()));
        app.place(0.0, 400.0, 600.0);
        assert_eq!(zoom(), large, "at work, the map stays where it is");
    }

    #[test]
    fn the_map_area_size_reaches_the_view() {
        // Drawing needs the device's GL (the tablet run checks it).
        let root = tempfile::tempdir().unwrap();
        let app = start(root.path());
        app.resize(400.0, 300.0);
        app.gl_lost();
        assert_eq!(app.state().view_size, Point::new(400.0, 300.0));
        app.resize(0.0, -5.0);
        assert_eq!(app.state().view_size, Point::new(1.0, 1.0), "never empty");
        assert!(app.send(Intent::FitView).handled);
    }
}
