//! The app's behaviour, shared by its UIs (ADR-0098).
//!
//! A UI sends [`Intent`]s and shows what the session asks for through
//! [`Event`]s: a question is answered with [`Intent::Answer`]. The
//! session owns the open map ([`Document`]) and decides what happens; the
//! UI only draws it and asks the user. Both the desktop (Slint) and the
//! Android (Compose) UI use the same session, which keeps them behaving the
//! same (ADR-0099).
//!
//! Behaviour moves here from `mapsloth-ui-slint` step by step (ADR-0098's
//! order). Until then, [`Session::document`], [`Session::document_mut`],
//! [`Session::selection_mut`] and [`Session::camera_mut`] let the
//! not-yet-moved UI code reach the map and its view; [`Context`] lends the
//! session what the UI still owns.

mod activity;
mod assets;
#[cfg(feature = "uniffi")]
mod ffi;
#[cfg(feature = "uniffi")]
pub use ffi::Pixels;
#[cfg(feature = "uniffi")]
uniffi::setup_scaffolding!("mapsloth_session");
mod checklist;
mod collections;
mod commands;
mod dragging;
mod drawing;
mod editing;
mod export;
mod file_names;
mod files;
mod import;
mod jobs;
mod levels;
mod library;
mod maps;
mod marks;
mod mods;
mod pack;
mod package;
mod portals;
mod print;
pub mod scenario;
mod search;
mod services;
mod settings;
mod stamps;
mod tools;
mod vtt;
mod wall_check;
mod wheel;

use std::{collections::VecDeque, path::PathBuf, sync::Arc};

pub use activity::{Activity, ActivityState, ActivitySummary};
pub use assets::{Assets, TEXTURE_SIDE};
pub use checklist::{CheckRow, CheckState};
pub use collections::{CollectionRow, CollectionView};
pub use commands::{
    Command, CommandGroup, DARKNESS_NAMES, GRIDS, PaletteRow, ViewSwitches, WindowChoice, score,
};
/// The domain model, for the types the UIs name.
pub use mapsloth_domain as domain;
/// The plugin API: tool panels and the ports plugins implement.
pub use mapsloth_plugin_api as plugin_api;
pub use package::PackageView;

/// Application types the UIs name: ports the composition root wires,
/// view data and the image cache. Application logic stays behind the
/// session (ADR-0098); the UIs depend on the session alone.
pub mod app {
    pub use mapsloth_application::{
        bake::LibraryLookup,
        camera::Camera,
        images::{ImageCache, ImageState},
        marks::{Entry as LegendEntry, Section as LegendSection, Swatch},
        pack_builder::PackBuilder,
        ports::{
            ASSET_PIXELS_PER_CELL, AssetError, AssetFacets, AssetImages, AssetLibrary,
            AssetLocation, AssetLookup, AssetQuery, AssetSummary, CollectionStore, DecodedImage,
            IdGenerator, Marks, NoAssets, PrefabStore, RecoveryStore, SceneRepository, Viewport,
        },
        print::paper::Paper,
        secrets::{Kept, MemorySecretStore, Secret, SecretError, SecretStore},
        selection::{Selection, SelectionColor},
        settings::{Settings, SettingsStore},
        snap::{Guide, SnapMode, SnapSettings},
    };
}
pub use drawing::{FrameInputs, stamp_thumbnail};
pub use editing::{DARKNESS, PALETTE, darkness_index};
pub use export::RESOLUTIONS;
pub use import::ImportView;
pub use jobs::Changed;
pub use levels::{
    LAYER_KIND_NAMES, LAYER_KINDS, LayerRow, LevelFields, LevelRow, TargetLayer, unit_label,
};
pub use library::{FilterRow, Filters};
pub use maps::{MapCard, map_cards, map_picture};
pub use mapsloth_application::{arrange::Arrange, map_size::Side, pack_builder::PackFormat};
use mapsloth_application::{
    autosave::Autosave,
    camera::Camera,
    document::{Document, new_scene},
    ports::{
        AssetError, AssetImages, AssetLibrary, AssetLookup, CollectionStore, IdGenerator,
        PrefabStore, Recovery, RecoveryStore, SceneRepository,
    },
    selection::Selection,
    snap::{Guide, SnapSettings},
};
use mapsloth_application::{pack_builder::PackBuilder, secrets::SecretStore};
use mapsloth_domain::{
    color::Color,
    door::DoorSound,
    geometry::Point,
    id::{DoorId, LayerId},
    scene::{ContentHash, GridKind, LayerKind},
};
use mapsloth_plugin_api::{
    Exporter, Handled, Importer, MapPackager, ModRuntime, Modifiers, PanelEvent, PrintWriter,
    Service, Tool, ToolKey, VttLink,
};
pub use marks::NoteMark;
use mods::ModRequest;
pub use mods::ModRow;
pub use pack::{PackEdit, PackForm, PackPicked, PackRow, PackTagSet, PackView};
pub use portals::{PortalLink, PortalMarker, PortalView};
pub use print::{
    PrintFile, PrintForm, PrintPreview, PrintRow,
    preview::{Composed, PagePlace, PageStroke, PageText},
    print_pieces, print_result_sizes,
};
pub use services::ServiceRow;
pub use settings::RECENT_ASSETS;
pub use stamps::{FileRow, Stamp, asset_locations, asset_name};
pub use tools::{PLACE_TOOL, PointerInput, SELECT_TOOL, ToolInfo, ToolPanel, drops, typed_value};
pub use vtt::{ConnForm, ConnView, SendForm, VttRow, VttView};
pub use wall_check::{NarrowDoor, WallIssues};
pub use wheel::{ToolWheel, WheelEntry};

/// Something the user wants done.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum Intent {
    /// Start a new map of this size in cells (asks to save the open one
    /// first if it has changes).
    NewMap(Point),
    /// Open a map file (asks to save the open one first, then for the file).
    OpenMap,
    /// Save the map (asks for a file if it was never saved).
    SaveMap,
    /// Save the map to a new file (asks for it).
    SaveMapAs,
    /// The open map is about to be closed: the app quits, or another map
    /// replaces it (asks to save it first); [`Session::take_close_allowed`]
    /// says whether it may.
    Close,
    /// Start a new map collection (asks where to keep it, ADR-0119).
    NewCollection,
    /// Open a map collection (asks for its file).
    OpenCollection,
    /// Close the collection; its maps with unsaved changes are kept.
    CloseCollection,
    /// Row `index` of the collection was picked: a map is shown (the one
    /// before keeps its unsaved changes), a category takes what is added.
    PickCollectionRow(usize),
    /// Fold or unfold category row `index`.
    FoldCollectionRow(usize),
    /// Start a map in the picked category, saved beside the collection.
    NewMapInCollection {
        /// Its name.
        name: String,
        /// Its size in cells.
        size: Point,
    },
    /// Add map files to the picked category (asks for them).
    AddMapsToCollection,
    /// Add the open map to the picked category (asks where to save it if
    /// it has no file).
    AddOpenMapToCollection,
    /// Add a category of this name to the picked one.
    AddCollectionCategory(String),
    /// Rename the picked category (the outermost: the collection).
    RenameCollectionCategory(String),
    /// Move the picked map or category into category `index` of
    /// [`CollectionView::categories`].
    MoveInCollection(usize),
    /// Move the picked map or category up (`> 0`) or down.
    StepInCollection(i32),
    /// Take the picked map (its file stays) or category (what it holds
    /// moves up) out of the collection.
    RemoveFromCollection,
    /// Say where the picked map, which is missing, is now (asks for it).
    LocateCollectionMap,
    /// Save every map with unsaved changes that has a file.
    SaveAllMaps,
    /// Writes the collection with its maps as one file, asking where
    /// (ADR-0120).
    PackCollection,
    /// Writes the collection as one file a VTT installs, e.g. a Foundry
    /// module, asking where (ADR-0132).
    PackageCollection {
        /// The images' format, an index of `Session::export_images`.
        images: usize,
        /// Pixels per grid cell.
        ppc: u32,
    },
    /// Offer the recovery copies left by an earlier run, one after another.
    OfferRecoveries,
    /// The autosave timer fired (ADR-0029).
    AutosaveTick,
    /// The answer to the question asked last.
    Answer(Answer),
    /// Switch to tool `id` (`Handled::No` if it is active already).
    SelectTool(String),
    /// A key that may switch to the tool it is the shortcut of.
    ToolShortcut(char),
    /// Switch to the tool that stamps prefabs (`Handled::No`: there is none).
    OpenPrefabTool,
    /// The pointer on the map, for the active tool.
    Pointer(PointerInput),
    /// A key for the active tool (`Handled::No`: it didn't use it).
    ToolKey(ToolKey),
    /// The wheel over the map with Shift or Alt, for the active tool
    /// (`Handled::No`: it didn't use it).
    ToolWheel {
        /// How far it turned.
        delta: f64,
        /// The keys held.
        modifiers: Modifiers,
    },
    /// Open the tool wheel around this point of the map area (logical
    /// pixels), or close the open one (ADR-0105). While it is open the
    /// pointer picks from it.
    ToggleToolWheel(Point),
    /// Finish open edits (typing in a panel, a drag) before undo or panning.
    Settle,
    /// A palette colour was picked: for the active tool if it takes it,
    /// else for the selected light, else for new objects and the selected
    /// ones (`None`: assets' own colours).
    PickColor(Option<Color>),
    /// Recolour only the selected objects (the inspector's Colour row).
    RecolorSelection(Option<Color>),
    /// An asset was picked in the library: it goes to the front of
    /// "Recent"; the active tool works with it, else the Place tool places
    /// it (`Handled::No`).
    PickAsset(ContentHash),
    /// The library's search text changed.
    SearchAssets(String),
    /// Turn "For this tool" (the active tool's assets only) on or off.
    LibraryForTool(bool),
    /// Turn "Recent" (only the assets picked lately) on or off.
    LibraryRecent(bool),
    /// Pick (or drop) the filter of a browse tree row; a section header
    /// opens or closes.
    PickFilter(String),
    /// Open or close a section or tag set of the browse tree.
    ToggleFilter(String),
    /// Drop every browse filter.
    ClearFilters,
    /// An asset from the library is dragged: a preview object follows
    /// the cursor over the map.
    DragAsset {
        /// The asset.
        asset: ContentHash,
        /// Where, in logical pixels of the map area (`None`: outside it).
        at: Option<Point>,
        /// Ctrl held (snapping toggled).
        ctrl: bool,
    },
    /// The dragged asset was let go: the preview stays on the map.
    DropAsset,
    /// Read the saved stamps again.
    RefreshStamps,
    /// The Stamps tab's search text changed.
    SearchStamps(String),
    /// Show level `index` (bottom first).
    SwitchLevel(usize),
    /// Add a level above the others (`below`: under them).
    AddLevel {
        /// Under the lowest level.
        below: bool,
    },
    /// Remove the current level.
    RemoveLevel,
    /// Rename the current level.
    RenameLevel(String),
    /// Typed floor and height of the current level.
    SetLevelHeights {
        /// Where its floor is.
        elevation: String,
        /// How high it is.
        height: String,
    },
    /// Move the selection to level `index`.
    MoveSelectionToLevel(usize),
    /// Remove the current level's painted terrain (asks first).
    RemoveTerrain,
    /// Show or hide a layer.
    ToggleLayerVisible(LayerId),
    /// Lock or unlock a layer: what is on a locked one can't be picked or
    /// changed.
    ToggleLayerLocked(LayerId),
    /// Add a layer above the target layer; new objects go on it.
    AddLayer,
    /// Remove the target layer (its content goes to the next one).
    RemoveLayer,
    /// Move the target layer up (`> 0`) or down.
    MoveLayer(i32),
    /// Rename the target layer.
    RenameLayer(String),
    /// Change the target layer's role.
    SetLayerKind(LayerKind),
    /// Change the target layer's opacity (0–1).
    SetLayerOpacity(f64),
    /// Send the target layer's objects to Foundry as tiles, or bake them.
    SetLayerTiles(bool),
    /// Move the selected objects or floor onto the target layer.
    MoveSelectionToLayer,
    /// New objects go on this layer.
    TargetLayer(LayerId),
    /// Export the map in format `format` (asks for the file).
    Export {
        /// Index into [`Session::export_formats`].
        format: usize,
        /// Index into [`Session::export_images`].
        images: usize,
        /// Pixels per grid cell.
        ppc: u32,
    },
    /// Import Dungeondraft packs into the library (asks for them).
    ImportPacks,
    /// Import a folder of images into the library (asks for it).
    ImportFolder,
    /// The pack builder was opened (ADR-0131).
    OpenPackBuilder,
    /// Starts another pack (asks about unsaved changes).
    NewPack,
    /// Opens a `.slothpack` in the builder (asks for it, and about unsaved
    /// changes).
    OpenPack,
    /// Adds images to the pack (asks for them).
    AddPackImages,
    /// Adds the images of a folder to the pack (asks for it).
    AddPackFolder,
    /// Image `row` of the pack was clicked.
    PickPackImage {
        /// Its row.
        row: usize,
        /// It joins the picked ones (or leaves them) instead of being the
        /// only one.
        more: bool,
    },
    /// Picks every image of the pack (`true`) or none.
    PickPackImages(bool),
    /// What the pack says about itself.
    SetPackForm(PackForm),
    /// Changes the picked images.
    EditPackImages(PackEdit),
    /// Gives a tag set of the pack its tags, with commas (none: it goes).
    SetPackTagSet {
        /// The tag set's name.
        name: String,
        /// Its tags.
        tags: String,
    },
    /// Writes the pack (asks where, unless its `.slothpack` is known).
    SavePack {
        /// The kind of file.
        format: PackFormat,
        /// The library imports it, too.
        import: bool,
    },
    /// Install a mod (asks for its file, and whether it may do what it
    /// wants, ADR-0134).
    InstallMod,
    /// Switch an installed mod on, allowing it what its row says, or off.
    SwitchMod {
        /// Its id.
        id: String,
        /// On.
        on: bool,
    },
    /// Delete an installed mod.
    RemoveMod(String),
    /// Stop activity `id`; what it did so far may stay (ADR-0137).
    StopActivity(u64),
    /// Try activity `id` again.
    RetryActivity(u64),
    /// The list of activities was looked at: results count as seen.
    ActivitiesSeen,
    /// Take the activities that are over out of the list.
    ClearActivities,
    /// Turn print mode on, with what the print panel asks for.
    EnterPrint(PrintForm),
    /// Back from print mode to the map.
    LeavePrint,
    /// The print panel changed: lay the print out again.
    PrintChanged(PrintForm),
    /// Print level `row` of the panel's list as `role` (its index in the
    /// row's roles).
    SetPrintRole {
        /// The row.
        row: usize,
        /// The role's index.
        role: usize,
    },
    /// Print level `row`'s roof as an overlay, or not.
    SetPrintRoof {
        /// The row.
        row: usize,
        /// Printed.
        roof: bool,
    },
    /// Move a level on the joined poster (see [`PagePlace`]) so its top
    /// left corner lies at `x`, `y`, in mm.
    MovePrintLevel {
        /// The level.
        level: usize,
        /// From the left.
        x: f64,
        /// From the top.
        y: f64,
    },
    /// Turn a level on the joined poster by 90°.
    TurnPrintLevel(usize),
    /// Arrange the levels automatically again.
    ArrangePrintLevels,
    /// Print levels of another map too (asks for it).
    PickPrintMap,
    /// Print only the open map's levels again.
    DropPrintMap,
    /// Save the print (asks where).
    SavePrint(PrintForm),
    /// Write the print into `folder`, for a printer
    /// ([`Event::PrintReady`]).
    PrintNow {
        /// What the panel asks for.
        form: PrintForm,
        /// Where the UI keeps files on their way to a printer.
        folder: PathBuf,
    },
    /// The send dialog opened on target `target` (0: File, then the
    /// connections; the UI keeps which one is chosen).
    VttOpened(usize),
    /// The send dialog's target changed (0: File, then the connections).
    VttTargetChanged(usize),
    /// List the chosen connection's worlds again.
    VttRefresh,
    /// A world was picked in the send dialog (`None`: none).
    VttWorldPicked(Option<usize>),
    /// A row of the *Where* tree was picked.
    VttRowPicked {
        /// The row.
        row: usize,
        /// The scene name typed (for what *Send* does).
        scene_name: String,
    },
    /// Create a folder in the picked world, in the picked folder.
    VttCreateFolder(String),
    /// Send the map to the chosen connection.
    VttSend(SendForm),
    /// *Update in Foundry*: send again where the map went last.
    VttQuickSend {
        /// Pixels per grid cell.
        ppc: u32,
    },
    /// *VTT connections* opened.
    ConnOpened,
    /// Another connection was picked there (the fields as they are go to
    /// the one shown first).
    ConnPicked {
        /// Its index among the connections.
        index: usize,
        /// The fields.
        form: ConnForm,
    },
    /// Add a connection.
    ConnAdd(ConnForm),
    /// Remove the connection shown, with its key.
    ConnRemove,
    /// Remove the connection's kept API key.
    ConnForgetKey,
    /// Check the connection shown (asks its relay for its worlds).
    ConnCheck(ConnForm),
    /// Take the fields into the connection shown.
    ConnApply(ConnForm),
    /// Check the map for the VTT again (`force`: even if it didn't change).
    Check {
        /// Check even if the map didn't change.
        force: bool,
    },
    /// Run the action of checklist row `index` (Fix or Show).
    CheckAction(usize),
    /// The command palette opened.
    PaletteOpened {
        /// The window's view switches.
        switches: ViewSwitches,
        /// What else is chosen in the window's own menus.
        choices: Vec<WindowChoice>,
    },
    /// The command palette's search text changed.
    PaletteSearch(String),
    /// Run the palette's row `index`.
    RunPaletteRow(usize),
    /// Run command `id` (see [`Command::id`]).
    RunCommand(String),
    /// Switch service plugin `id` on or off.
    ToggleService(String),
    /// Centre the view on the next Wall check issue.
    NextWallIssue,
    /// Remove overlapping wall pieces on the current level.
    FixOverlaps,
    /// Link the selected portal to a portal in another map (asks for it).
    PortalChooseMap,
    /// Link the selected portal to the other map's portal `index`.
    PortalLink(usize),
    /// Follow the selected portal (into another map: asks about unsaved
    /// changes first).
    PortalFollow,
    /// The session signalled news ([`SessionPorts::changed`]): take what
    /// the background jobs handed back.
    Poll,
    /// A stamp was picked in the library: the tool that stamps prefabs
    /// gets it (`Handled::No`: there is none).
    PickPrefab(String),
    /// A control of the tool panel shown changed.
    Panel(PanelEvent),
    /// A number was typed into number widget `id` of the tool panel
    /// (`Handled::No`: it isn't one).
    PanelNumber {
        /// The widget.
        id: String,
        /// What was typed.
        text: String,
    },
    /// Undo the last edit.
    Undo,
    /// Redo the last undone edit.
    Redo,
    /// Esc: cancels the active tool's draft, else an open edit, else leaves
    /// the tool, else deselects (`Handled::Yes`: the active tool used it).
    Cancel,
    /// Select every visible object.
    SelectAll,
    /// Delete the selected objects, else the selected element (the active
    /// tool first, e.g. taking back a point).
    Delete,
    /// Turn the selected objects by this many degrees.
    Rotate(f64),
    /// Scale the selected objects by this factor.
    Scale(f64),
    /// Move the selected objects by this many cells.
    Nudge(Point),
    /// Move the selected objects back or forward among overlapping ones.
    Arrange(Arrange),
    /// Copy the selected objects (`true`: cut them).
    Copy {
        /// Delete them too.
        cut: bool,
    },
    /// Paste what was copied at the cursor over the map (logical pixels of
    /// the map area), else a cell off where it came from.
    Paste(Option<Point>),
    /// Switch the selected light on or off, else open or close the
    /// selected door.
    ToggleSelected,
    /// Grow or shrink the selected light's radius by this factor.
    ResizeLight(f64),
    /// Change the grid's kind.
    SetGridKind(GridKind),
    /// Change the map's darkness (0 daylight … 1 pitch dark).
    SetDarkness(f64),
    /// Add (`cells` > 0) or remove cells at a side of the map (asks first
    /// if something would end up outside it).
    ResizeMap {
        /// Where.
        side: Side,
        /// How many rows or columns.
        cells: i32,
    },
    /// Fit the whole map into the view.
    FitView,
    /// Pan the view by this many logical pixels.
    Pan(Point),
    /// Zoom the view by `factor`, keeping `at` (logical pixels) in place.
    Zoom {
        /// The point that stays.
        at: Point,
        /// More than 1 zooms in.
        factor: f64,
    },
}

/// An answer to a question the session asked through an [`Event`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum Answer {
    /// To [`Event::AskSaveChanges`].
    SaveChanges(SaveChoice),
    /// To [`Event::AskStopWork`]: cancel the work and close (`true`).
    StopWork(bool),
    /// To [`Event::AskPath`]: the file picked, `None` if cancelled.
    Path(Option<PathBuf>),
    /// To [`Event::AskRestore`]: restore the copy (`true`) or delete it.
    Restore(bool),
    /// To [`Event::AskShrinkMap`]: remove the cells anyway (`true`).
    ShrinkMap(bool),
    /// To [`Event::AskRemoveMod`]: remove it (`true`).
    RemoveMod(bool),
    /// To [`Event::AskRemoveTerrain`]: remove it (`true`).
    RemoveTerrain(bool),
    /// To [`Event::AskReplaceFiles`]: replace them (`true`).
    ReplaceFiles(bool),
    /// To [`Event::AskPacks`], [`Event::AskImages`], [`Event::AskMaps`] and [`Event::AskMods`]: the files picked (none: cancelled).
    Paths(Vec<PathBuf>),
    /// To [`Event::AskImportRestricted`]: import them anyway (`true`).
    ImportRestricted(bool),
    /// To [`Event::AskInstallMod`]: install it and let it do that (`true`).
    InstallMod(bool),
    /// To [`Event::AskUpdateScene`] and [`Event::AskReplaceScene`]: send
    /// (`true`).
    SendScene(bool),
}

/// What to do with unsaved changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum SaveChoice {
    /// Save them first.
    Save,
    /// Drop them.
    Discard,
    /// Don't go on.
    Cancel,
}

/// Something the UI shows, or asks the user.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum Event {
    /// Ask whether to save the changes to map `map` first; answer with
    /// [`Answer::SaveChanges`].
    AskSaveChanges {
        /// The map's name.
        map: String,
    },
    /// Ask whether to cancel what runs in the background and close;
    /// answer with [`Answer::StopWork`]. MapSloth closes once it stopped.
    AskStopWork {
        /// The titles of what runs.
        running: Vec<String>,
        /// It was cancelled already and hasn't stopped yet: a `true` now
        /// closes without waiting.
        stopping: bool,
    },
    /// Ask for a file; answer with [`Answer::Path`].
    AskPath(PathRequest),
    /// Offer a recovery copy left by an earlier run; answer with
    /// [`Answer::Restore`].
    AskRestore {
        /// The map's name.
        map: String,
        /// The file it belongs to, if it was saved before.
        file: Option<PathBuf>,
        /// When it was autosaved, in words ("a minute ago").
        saved: String,
    },
    /// Ask whether to remove cells that leave things outside the map;
    /// answer with [`Answer::ShrinkMap`].
    AskShrinkMap {
        /// What ends up outside ("4 objects and 1 wall").
        lost: String,
    },
    /// Ask for packs to import (several files of this kind); answer with
    /// [`Answer::Paths`].
    AskPacks {
        /// The kind of file.
        filter: FileFilter,
    },
    /// Ask for images to add to the pack being built; answer with
    /// [`Answer::Paths`].
    AskImages {
        /// The kinds of image.
        filter: FileFilter,
    },
    /// Ask for maps to add to the collection (several files of this kind);
    /// answer with [`Answer::Paths`].
    AskMaps {
        /// The kind of file.
        filter: FileFilter,
    },
    /// Ask whether to import packs whose authors ask other mapping
    /// software not to read them (never refused, ADR-0031); answer with
    /// [`Answer::ImportRestricted`].
    AskImportRestricted {
        /// The packs' names.
        packs: Vec<String>,
    },
    /// Ask for mods to install (several files of this kind); answer with
    /// [`Answer::Paths`].
    AskMods {
        /// The kind of file.
        filter: FileFilter,
    },
    /// Ask whether to install a mod and let it do what it wants; answer
    /// with [`Answer::InstallMod`].
    AskInstallMod {
        /// Its name.
        name: String,
        /// Its version and who says to have made it.
        by: String,
        /// What it does, in its own words.
        description: String,
        /// What it may do then, in words.
        may: Vec<String>,
        /// The version and author of the installed mod it replaces.
        replaces: Option<String>,
    },
    /// Assets were imported: what the UI cached about them is stale.
    LibraryImported,
    /// The library shows its Stamps tab (`true`) or its Assets tab: the
    /// tool just chosen picks from there.
    ShowStamps(bool),
    /// Ask before updating scene `name` sent to `world` earlier; answer
    /// with [`Answer::SendScene`].
    AskUpdateScene {
        /// The scene's name.
        name: String,
        /// The world's title.
        world: String,
    },
    /// Ask before updating a scene MapSloth didn't send in `world`; answer
    /// with [`Answer::SendScene`].
    AskReplaceScene {
        /// The world's title.
        world: String,
    },
    /// Fill the send dialog's fields.
    FillSendFields {
        /// The scene's name.
        scene_name: String,
        /// Shown in the navigation.
        navigation: bool,
        /// Activated.
        activate: bool,
        /// Starts at the map's view.
        start_view: bool,
    },
    /// Close the send dialog (the send runs).
    CloseSendDialog,
    /// Choose *File* as the send target again (the connection chosen was
    /// removed).
    SendTargetReset,
    /// Open *VTT connections* (there is none to send with).
    OpenVttConnections,
    /// Open the send dialog on target `target` (0: File, then the
    /// connections).
    OpenSendDialog(usize),
    /// A command the window does itself (a dialog, a view switch): its
    /// name.
    WindowCommand(String),
    /// A folder was created: the new folder's field empties.
    FolderCreated,
    /// Fill *VTT connections*' fields with the connection shown.
    FillConnFields {
        /// Its name.
        name: String,
        /// Its relay's address.
        url: String,
        /// Smaller images.
        smaller: bool,
    },
    /// The typed API key was kept: its field empties.
    ConnKeyTaken,
    /// Ask whether to replace files an export would write; answer with
    /// [`Answer::ReplaceFiles`].
    AskReplaceFiles {
        /// The folder they are in.
        folder: PathBuf,
        /// Their names, relative to the folder.
        files: Vec<String>,
    },
    /// A print is written: hand it to a printer.
    PrintReady(PrintFile),
    /// Ask whether to remove mod `name`; answer with
    /// [`Answer::RemoveMod`].
    AskRemoveMod {
        /// The mod's name.
        name: String,
    },
    /// Ask whether to remove the painted terrain of level `level`;
    /// answer with [`Answer::RemoveTerrain`].
    AskRemoveTerrain {
        /// The level's name.
        level: String,
    },
    /// Play a door sound (ADR-0085).
    PreviewSound(DoorSound),
    /// Something failed; tell the user.
    Error {
        /// What was tried ("Could not save map").
        title: String,
        /// What went wrong.
        message: String,
    },
}

/// The file a question asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum PathRequest {
    /// A map to open, of one of these kinds.
    Open {
        /// The kinds of file that open.
        filters: Vec<FileFilter>,
    },
    /// Where to export the map to, as one of these kinds (the chosen one
    /// first).
    Export {
        /// The file name suggested (without extension).
        suggested: String,
        /// The kinds of file written.
        filters: Vec<FileFilter>,
    },
    /// A folder of images to import.
    Folder,
    /// Where to save the map.
    Save {
        /// The file name suggested.
        suggested: String,
        /// The kind of file written.
        filter: FileFilter,
    },
}

/// A kind of file, for a file picker.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct FileFilter {
    /// Its name ("MapSloth map").
    pub name: String,
    /// Its extensions, without the dot.
    pub extensions: Vec<String>,
}

/// The ports the session works with, from the composition root.
pub struct SessionPorts {
    /// Reads and writes map files (shared with UI code that reads other
    /// maps, until it moves here).
    pub repository: Arc<dyn SceneRepository>,
    /// Keeps recovery copies (ADR-0029).
    pub recovery: Box<dyn RecoveryStore>,
    /// Keeps map collections (ADR-0119).
    pub collections: Arc<dyn CollectionStore>,
    /// Builds asset packs (ADR-0131).
    pub packs: Arc<dyn PackBuilder>,
    /// Maps of other tools that open as new maps.
    pub importers: Vec<Arc<dyn Importer>>,
    /// The editing tools (ADR-0036).
    pub tools: Vec<Box<dyn Tool>>,
    /// The saved stamps (ADR-0034).
    pub prefabs: Box<dyn PrefabStore>,
    /// Export formats (the first is the default).
    pub exporters: Vec<Arc<dyn Exporter>>,
    /// Opens the asset library again, for background jobs.
    pub open_library: OpenLibrary,
    /// Decodes asset images (for baking).
    pub images: Arc<dyn AssetImages>,
    /// Writes collections as one file for a VTT (ADR-0132).
    pub packager: Arc<dyn MapPackager>,
    /// Writes printed posters (ADR-0091).
    pub printer: Arc<dyn PrintWriter>,
    /// Running VTTs a map can be sent to (ADR-0073).
    pub links: Vec<Arc<dyn VttLink>>,
    /// The installed mods (ADR-0134).
    pub mods: Arc<dyn ModRuntime>,
    /// Where the connections' API keys are kept (ADR-0078).
    pub secrets: Arc<dyn SecretStore>,
    /// Background plugins, e.g. the MCP server (ADR-0038).
    pub services: Vec<Box<dyn Service>>,
    /// The change signal (ADR-0098): called from any thread when the
    /// session has news; the UI then sends [`Intent::Poll`].
    pub changed: Changed,
}

/// Opens another handle to the asset library, e.g. for a background job.
pub type OpenLibrary =
    Arc<dyn Fn() -> Result<Box<dyn AssetLibrary + Send>, AssetError> + Send + Sync>;

/// What the UI still owns and lends the session for one intent, until its
/// step of ADR-0098 moves it here.
pub struct Context<'a> {
    /// New ids (a new map, an imported one, what tools add).
    pub ids: &'a mut dyn IdGenerator,
    /// The asset library (importers look assets up in it).
    pub library: &'a dyn AssetLibrary,
    /// Asset sizes and properties, for the tools.
    pub assets: &'a dyn AssetLookup,
    /// The map area's size in logical pixels.
    pub view_size: Point,
    /// Snapping as set, without Ctrl.
    pub snap: SnapSettings,
}

impl Context<'_> {
    /// The same state, read-only.
    pub fn look(&self) -> ViewContext<'_> {
        ViewContext {
            assets: self.assets,
            view_size: self.view_size,
            snap: self.snap,
        }
    }
}

/// What the UI still owns and lends the session to look at, like
/// [`Context`].
pub struct ViewContext<'a> {
    /// Asset sizes and properties.
    pub assets: &'a dyn AssetLookup,
    /// The map area's size in logical pixels.
    pub view_size: Point,
    /// Snapping as set, without Ctrl.
    pub snap: SnapSettings,
}

/// What the session is waiting for an answer to.
enum Pending {
    /// Whether to save the changes, then go on with `then`.
    SaveChanges(After),
    /// Whether to cancel the work (or not to wait for it any longer) and
    /// close.
    StopWork { stopping: bool },
    /// Where to save, then go on with `then`.
    SavePath(After),
    /// The map to open.
    OpenPath,
    /// Where to keep a new collection.
    NewCollection,
    /// The collection to open.
    OpenCollection,
    /// Where the packed collection goes.
    PackCollection,
    /// Where the collection's package for a VTT goes.
    PackageCollection(package::PendingPackage),
    /// The maps to add to the collection.
    CollectionMaps,
    /// Where this missing map is now.
    LocateMap(PathBuf),
    /// Whether to restore the first of these copies.
    Restore(VecDeque<Recovery>),
    /// Whether to remove cells anyway.
    ShrinkMap(editing::Shrink),
    /// Whether to remove this mod.
    RemoveMod(String),
    /// Whether to remove the current level's terrain.
    RemoveTerrain,
    /// Where to export to.
    ExportPath(export::PendingExport),
    /// Whether to replace the files the export would write.
    ExportReplace(export::PendingExport),
    /// Whether to save the pack's changes, then go on.
    PackChanges(pack::Then),
    /// The pack to build on.
    PackOpen,
    /// The images to add to the pack.
    PackImages,
    /// The folder whose images to add to the pack.
    PackFolder,
    /// Where the pack goes, and whether the library imports it.
    PackPath(PackFormat, bool),
    /// The packs to import.
    ImportPaths,
    /// The folder to import.
    ImportFolder,
    /// Whether to import these, some asking not to be read.
    ImportRestricted(Vec<PathBuf>),
    /// The mods to install.
    ModPaths,
    /// Whether to install a mod.
    InstallMod(ModRequest),
    /// Another map to print levels of.
    PrintMap,
    /// Where to save the print.
    PrintPath,
    /// Whether to send over the scene found.
    SendScene(Box<vtt::Check>),
    /// Another map to link the selected portal to.
    PortalMap,
    /// Whether to replace this file, which the name picked for another
    /// question turned out to mean.
    ReplaceNamed(Box<Pending>, PathBuf),
}

/// What comes after the open map's changes are dealt with.
#[derive(Debug, Clone, PartialEq)]
enum After {
    Nothing,
    NewMap(Point),
    Open,
    Close,
    /// Into the map a portal leads to.
    Follow(Box<portals::Elsewhere>),
    /// To this map of the collection.
    Switch(PathBuf),
    /// Into the collection.
    AddToCollection,
}

/// The open map and what happens to it.
pub struct Session {
    ports: SessionPorts,
    document: Document,
    autosave: Autosave,
    collections: collections::Collections,
    tools: tools::Tools,
    mods: mods::Mods,
    selection: Selection,
    /// `None` until the first frame knows the view's size (then fitted).
    camera: Option<Camera>,
    /// The view was fitted and nothing was done since: it is fitted again
    /// when the map area changes, e.g. as a panel of the map before goes.
    just_fitted: bool,
    color: Option<Color>,
    clipboard: Option<editing::Clipboard>,
    library: library::Library,
    drag: Option<dragging::Drag>,
    stamps: stamps::Stamps,
    levels_revision: u64,
    jobs: jobs::Jobs,
    /// The library search's thread.
    search: search::Search,
    activities: activity::Activities,
    import: Option<ImportView>,
    /// The pack builder.
    bench: pack::Bench,
    print: print::PrintMode,
    vtt: vtt::Vtt,
    checklist: checklist::Checklist,
    palette: commands::Palette,
    services: Vec<services::Hosted>,
    wall_check: wall_check::WallCheck,
    wheel: wheel::Wheel,
    link_choice: Option<portals::LinkChoice>,
    /// The door whose opening is being previewed, since when (ADR-0069).
    door_preview: Option<(DoorId, std::time::Instant)>,
    below: drawing::Below,
    guides: Vec<Guide>,
    pending: Option<Pending>,
    events: VecDeque<Event>,
    status: Option<String>,
    close_allowed: bool,
    /// Closing waits for the background work to stop.
    closing: bool,
}

impl Session {
    /// A session on a new, empty map (new ids from `ids`).
    pub fn with_new_map(ports: SessionPorts, ids: &mut dyn IdGenerator) -> Self {
        Self::new(ports, Document::new(new_scene(ids)))
    }

    /// A session on `document`.
    pub fn new(mut ports: SessionPorts, document: Document) -> Self {
        let tools = tools::Tools::new(std::mem::take(&mut ports.tools));
        let jobs = jobs::Jobs::new(Arc::clone(&ports.changed));
        let vtt = vtt::Vtt::new(ports.links.clone(), Arc::clone(&ports.secrets));
        let services = std::mem::take(&mut ports.services)
            .into_iter()
            .map(services::Hosted::new)
            .collect();
        Self {
            ports,
            tools,
            mods: mods::Mods::default(),
            document,
            selection: Selection::default(),
            camera: None,
            just_fitted: false,
            color: None,
            clipboard: None,
            library: library::Library::default(),
            drag: None,
            stamps: stamps::Stamps::default(),
            levels_revision: 0,
            jobs,
            search: search::Search::default(),
            activities: Default::default(),
            import: None,
            bench: pack::Bench::default(),
            print: print::PrintMode::default(),
            vtt,
            checklist: checklist::Checklist::default(),
            palette: commands::Palette::default(),
            services,
            wall_check: wall_check::WallCheck::default(),
            wheel: wheel::Wheel::default(),
            link_choice: None,
            door_preview: None,
            below: drawing::Below::default(),
            guides: Vec::new(),
            autosave: Autosave::default(),
            collections: collections::Collections::default(),
            pending: None,
            events: VecDeque::new(),
            status: None,
            close_allowed: false,
            closing: false,
        }
    }

    /// Does what `intent` asks; questions and messages come out of
    /// [`next_event`](Self::next_event). `Handled::No` where the intent
    /// says so: the UI goes on with what it does otherwise.
    pub fn dispatch(&mut self, intent: Intent, cx: &mut Context) -> Handled {
        // Polling only takes in what came from the background.
        if !matches!(intent, Intent::Poll) {
            self.just_fitted = false;
        }
        // Using something else closes the tool wheel (what runs by itself,
        // like the export check, doesn't); Esc does only that.
        if matches!(
            intent,
            Intent::Cancel
                | Intent::SelectTool(_)
                | Intent::ToolShortcut(_)
                | Intent::OpenPrefabTool
                | Intent::Pan(_)
                | Intent::Zoom { .. }
                | Intent::FitView
        ) && self.close_tool_wheel() == Handled::Yes
            && matches!(intent, Intent::Cancel)
        {
            return Handled::Yes;
        }
        match intent {
            Intent::NewMap(size) => self.confirm(After::NewMap(size), cx),
            Intent::OpenMap => self.confirm(After::Open, cx),
            Intent::Close => self.close(cx),
            Intent::SaveMap => self.save(false, After::Nothing, cx),
            Intent::SaveMapAs => self.save(true, After::Nothing, cx),
            Intent::NewCollection => self.new_collection(),
            Intent::OpenCollection => self.open_collection(),
            Intent::CloseCollection => self.close_collection(),
            Intent::PickCollectionRow(row) => self.pick_collection_row(row, cx),
            Intent::FoldCollectionRow(row) => self.fold_collection_row(row),
            Intent::NewMapInCollection { name, size } => {
                self.new_map_in_collection(&name, size, cx);
            }
            Intent::AddMapsToCollection => self.add_maps_to_collection(),
            Intent::AddOpenMapToCollection => self.add_open_map_to_collection(cx),
            Intent::AddCollectionCategory(name) => self.add_collection_category(&name, cx.ids),
            Intent::RenameCollectionCategory(name) => self.rename_collection_category(&name),
            Intent::MoveInCollection(category) => self.move_in_collection(category),
            Intent::StepInCollection(steps) => self.step_in_collection(steps),
            Intent::RemoveFromCollection => self.remove_from_collection(),
            Intent::LocateCollectionMap => self.locate_collection_map(),
            Intent::SaveAllMaps => self.save_all_maps(),
            Intent::PackCollection => self.pack_collection(),
            Intent::PackageCollection { images, ppc } => self.package_collection(images, ppc),
            Intent::OfferRecoveries => self.offer_recoveries(),
            Intent::AutosaveTick => self.autosave_tick(),
            Intent::Answer(answer) => self.answer(answer, cx),
            Intent::SelectTool(id) => return self.select_tool(&id, cx),
            Intent::ToolShortcut(key) => return self.tool_shortcut(key, cx),
            Intent::OpenPrefabTool => {
                if self.open_prefab_tool(cx).is_none() {
                    self.set_status("No tool stamps prefabs".into());
                    return Handled::No;
                }
            }
            Intent::Pointer(input) => {
                if self.wheel_pointer(&input, cx) == Handled::Yes {
                    return Handled::Yes;
                }
                return self.pointer(input, cx);
            }
            Intent::ToggleToolWheel(at) => self.toggle_tool_wheel(at, cx),
            Intent::ToolKey(key) => return self.tool_key(key, cx),
            Intent::ToolWheel { delta, modifiers } => {
                return self.mouse_wheel(delta, modifiers, cx);
            }
            Intent::Settle => self.settle(cx),
            Intent::PickColor(color) => self.pick_color(color, cx),
            Intent::RecolorSelection(color) => self.recolor_selection(color, cx),
            Intent::PickAsset(asset) => return self.pick_asset(asset, cx),
            Intent::SearchAssets(text) => self.search_text(text),
            Intent::LibraryForTool(on) => self.set_for_tool(on),
            Intent::LibraryRecent(on) => self.set_show_recent(on),
            Intent::PickFilter(key) => self.pick_filter(&key),
            Intent::ToggleFilter(key) => self.toggle_filter(&key),
            Intent::ClearFilters => self.clear_filters(),
            Intent::DragAsset { asset, at, ctrl } => self.drag_asset(asset, at, ctrl, cx),
            Intent::DropAsset => self.drop_asset(),
            Intent::RefreshStamps => self.refresh_stamps(),
            Intent::SearchStamps(text) => self.search_stamps(&text),
            Intent::SwitchLevel(index) => self.switch_level(index),
            Intent::AddLevel { below } => self.add_level(below, cx.ids),
            Intent::RemoveLevel => self.remove_level(),
            Intent::RenameLevel(name) => self.rename_level(&name),
            Intent::SetLevelHeights { elevation, height } => {
                self.levels_revision += 1;
                self.set_level_heights(&elevation, &height);
            }
            Intent::MoveSelectionToLevel(index) => self.move_selection_to_level(index, cx.ids),
            Intent::RemoveTerrain => self.remove_terrain(),
            Intent::ToggleLayerVisible(id) => self.toggle_layer_visible(id),
            Intent::ToggleLayerLocked(id) => self.toggle_layer_locked(id),
            Intent::AddLayer => self.add_layer(cx.ids),
            Intent::RemoveLayer => self.remove_layer(),
            Intent::MoveLayer(steps) => self.move_layer(steps),
            Intent::RenameLayer(name) => self.rename_layer(&name),
            Intent::SetLayerKind(kind) => self.set_layer_kind(kind),
            Intent::SetLayerOpacity(opacity) => self.set_layer_opacity(opacity),
            Intent::SetLayerTiles(on) => self.set_layer_tiles(on),
            Intent::MoveSelectionToLayer => self.move_selection_to_layer(),
            Intent::TargetLayer(id) => self.target_layer_picked(id),
            Intent::Export {
                format,
                images,
                ppc,
            } => self.export(format, images, ppc),
            Intent::Poll => {
                self.poll(cx);
                self.close_when_stopped(cx);
            }
            Intent::ImportPacks => self.import_packs(),
            Intent::ImportFolder => self.import_folder(),
            Intent::OpenPackBuilder => self.open_pack_builder(cx.ids),
            Intent::NewPack => self.leave_pack(pack::Then::New, cx),
            Intent::OpenPack => self.leave_pack(pack::Then::Open, cx),
            Intent::AddPackImages => self.add_pack_images(),
            Intent::AddPackFolder => self.add_pack_folder(),
            Intent::PickPackImage { row, more } => self.pick_pack_row(row, more),
            Intent::PickPackImages(all) => self.pick_pack_rows(all),
            Intent::SetPackForm(form) => self.set_pack_form(form),
            Intent::EditPackImages(edit) => self.edit_pack_images(edit),
            Intent::SetPackTagSet { name, tags } => self.set_pack_tag_set(&name, &tags),
            Intent::SavePack { format, import } => self.save_pack(format, import),
            Intent::InstallMod => self.install_mod(),
            Intent::SwitchMod { id, on } => self.switch_mod(&id, on, cx),
            Intent::RemoveMod(id) => self.ask_to_remove_mod(id),
            Intent::StopActivity(id) => self.stop_activity(id),
            Intent::RetryActivity(id) => self.retry_activity(id),
            Intent::ActivitiesSeen => self.activities_seen(),
            Intent::ClearActivities => self.clear_activities(),
            Intent::EnterPrint(form) => self.enter_print(form),
            Intent::LeavePrint => self.leave_print(),
            Intent::PrintChanged(form) => self.print_changed(form),
            Intent::SetPrintRole { row, role } => self.set_print_role(row, role),
            Intent::SetPrintRoof { row, roof } => self.set_print_roof(row, roof),
            Intent::MovePrintLevel { level, x, y } => self.move_print_level(level, x, y),
            Intent::TurnPrintLevel(level) => self.turn_print_level(level),
            Intent::ArrangePrintLevels => self.arrange_print_levels(),
            Intent::PickPrintMap => self.pick_print_map(),
            Intent::DropPrintMap => self.drop_print_map(),
            Intent::SavePrint(form) => self.save_print(form),
            Intent::PrintNow { form, folder } => self.print_now(form, &folder),
            Intent::VttOpened(target) => self.vtt_opened(target),
            Intent::VttTargetChanged(target) => self.vtt_target_changed(target),
            Intent::VttRefresh => self.vtt_refresh(),
            Intent::VttWorldPicked(world) => self.vtt_world_picked(world),
            Intent::VttRowPicked { row, scene_name } => self.vtt_row_picked(row, scene_name),
            Intent::VttCreateFolder(name) => self.vtt_create_folder(&name),
            Intent::VttSend(form) => self.vtt_send(form),
            Intent::VttQuickSend { ppc } => self.vtt_quick_send(ppc),
            Intent::ConnOpened => self.conn_opened(),
            Intent::ConnPicked { index, form } => self.conn_picked(index, &form),
            Intent::ConnAdd(form) => self.conn_add(&form),
            Intent::ConnRemove => self.conn_remove(),
            Intent::ConnForgetKey => self.conn_forget_key(),
            Intent::ConnCheck(form) => self.conn_check(&form),
            Intent::ConnApply(form) => self.conn_apply(&form),
            Intent::Check { force } => self.check(force, cx.library),
            Intent::CheckAction(index) => self.check_action(index, cx),
            Intent::PaletteOpened { switches, choices } => self.palette_opened(&switches, choices),
            Intent::PaletteSearch(query) => self.palette_search(&query),
            Intent::RunPaletteRow(index) => self.run_palette_row(index, cx),
            Intent::RunCommand(id) => self.run_command(&id, cx),
            Intent::ToggleService(id) => self.toggle_service(&id),
            Intent::NextWallIssue => self.next_wall_issue(),
            Intent::FixOverlaps => self.fix_overlaps(cx),
            Intent::PortalChooseMap => self.portal_choose_map(),
            Intent::PortalLink(index) => self.portal_link(index),
            Intent::PortalFollow => self.portal_follow(cx),
            Intent::PickPrefab(key) => return self.prefab_picked(&key, cx),
            Intent::Panel(event) => return self.panel_event(&event, cx),
            Intent::PanelNumber { id, text } => return self.panel_number(&id, &text, cx),
            Intent::Undo => self.history_step(false, cx),
            Intent::Redo => self.history_step(true, cx),
            Intent::Cancel => return self.cancel(cx),
            Intent::SelectAll => self.select_all(),
            Intent::Delete => self.delete(cx),
            Intent::Rotate(degrees) => self.rotate(degrees),
            Intent::Scale(factor) => self.scale(factor),
            Intent::Nudge(by) => self.nudge(by),
            Intent::Arrange(how) => self.arrange(how, cx),
            Intent::Copy { cut } => self.copy(cut, cx),
            Intent::Paste(at) => self.paste(at, cx),
            Intent::ToggleSelected => self.toggle_selected(),
            Intent::ResizeLight(factor) => self.resize_light(factor),
            Intent::SetGridKind(kind) => self.set_grid_kind(kind),
            Intent::SetDarkness(darkness) => self.set_darkness(darkness),
            Intent::ResizeMap { side, cells } => self.resize_map(side, cells),
            Intent::FitView => self.camera = None,
            Intent::Pan(by) => self.pan(by, cx),
            Intent::Zoom { at, factor } => self.zoom(at, factor, cx),
        }
        Handled::Yes
    }

    /// The next thing to show or ask, oldest first.
    pub fn next_event(&mut self) -> Option<Event> {
        self.events.pop_front()
    }

    /// The status line set since the last call, if any.
    pub fn take_status(&mut self) -> Option<String> {
        self.status.take()
    }

    /// Whether an [`Intent::Close`] went through (once).
    pub fn take_close_allowed(&mut self) -> bool {
        std::mem::take(&mut self.close_allowed)
    }

    /// The open map. Transitional (ADR-0098): for UI code whose behaviour
    /// hasn't moved into the session yet.
    pub fn document(&self) -> &Document {
        &self.document
    }

    /// The open map, to change. Transitional, like [`document`](Self::document).
    pub fn document_mut(&mut self) -> &mut Document {
        &mut self.document
    }

    /// Replaces the open map without asking (after an [`Intent::Close`]
    /// went through). Transitional, like [`document`](Self::document): for
    /// following a portal into another map until portals move here.
    pub fn replace_document(&mut self, document: Document) {
        self.set_document(document);
    }

    /// Opens `document` in place of the open map: what was selected and
    /// the view belong to the old one.
    fn set_document(&mut self, document: Document) {
        self.document = document;
        // The old map's recovery copy, if its changes weren't dealt with, stays.
        self.autosave = Autosave::default();
        self.forget_view();
    }

    fn set_status(&mut self, status: String) {
        self.status = Some(status);
    }

    fn ask(&mut self, event: Event, pending: Pending) {
        self.events.push_back(event);
        self.pending = Some(pending);
    }

    fn fail(&mut self, title: &str, message: String) {
        self.events.push_back(Event::Error {
            title: title.into(),
            message,
        });
    }

    /// The ending of the file a pending question asks a name for.
    fn extension_asked(&self, pending: &Pending) -> Option<String> {
        let extension = match pending {
            Pending::SavePath(_) => files::MAP_EXTENSION,
            Pending::NewCollection | Pending::PackCollection => files::COLLECTION_EXTENSION,
            Pending::PackageCollection(package) => package.extension(),
            Pending::PackPath(format, _) => format.extension(),
            Pending::PrintPath => self.ports.printer.extension(),
            _ => return None,
        };
        Some(extension.into())
    }

    /// Gives a picked file name its ending. The file picker only asked
    /// about replacing the name it was given: if another file has the full
    /// one, this asks (`None`), and goes on once that is answered.
    fn named(&mut self, pending: Pending, answer: Answer) -> Option<(Pending, Answer)> {
        match (pending, answer) {
            (Pending::ReplaceNamed(asked, path), Answer::ReplaceFiles(true)) => {
                Some((*asked, Answer::Path(Some(path))))
            }
            (Pending::ReplaceNamed(asked, _), _) => {
                self.set_status("Nothing was written: the name is taken".into());
                Some((*asked, Answer::Path(None)))
            }
            (pending, Answer::Path(Some(picked))) => {
                let Some(extension) = self.extension_asked(&pending) else {
                    return Some((pending, Answer::Path(Some(picked))));
                };
                let path = files::with_extension(picked.clone(), &extension);
                if path == picked || !self.ports.collections.exists(&path) {
                    return Some((pending, Answer::Path(Some(path))));
                }
                let folder = path.parent().unwrap_or(&path).to_path_buf();
                let file = path.file_name().unwrap_or_default().to_string_lossy();
                self.ask(
                    Event::AskReplaceFiles {
                        folder,
                        files: vec![file.into_owned()],
                    },
                    Pending::ReplaceNamed(Box::new(pending), path),
                );
                None
            }
            other => Some(other),
        }
    }

    fn answer(&mut self, answer: Answer, cx: &mut Context) {
        let Some(pending) = self.pending.take() else {
            return;
        };
        let Some((pending, answer)) = self.named(pending, answer) else {
            return;
        };
        match (pending, answer) {
            (Pending::SaveChanges(then), Answer::SaveChanges(choice)) => match choice {
                SaveChoice::Save => self.save(false, then, cx),
                SaveChoice::Discard => self.go_on(then, cx),
                SaveChoice::Cancel => {}
            },
            (Pending::RemoveMod(id), Answer::RemoveMod(true)) => self.remove_mod(&id, cx),
            (Pending::StopWork { stopping }, Answer::StopWork(true)) => {
                self.stop_work_and_close(stopping, cx);
            }
            (Pending::SavePath(then), Answer::Path(Some(path))) => {
                self.save_and_go_on(Some(path), then, cx);
            }
            (Pending::OpenPath, Answer::Path(Some(path))) => {
                if let Err(e) = self.open(&path, cx) {
                    self.fail("Could not open map", e.to_string());
                }
            }
            (Pending::NewCollection, Answer::Path(Some(path))) => {
                self.new_collection_picked(path, cx.ids);
            }
            (Pending::PackCollection, Answer::Path(Some(path))) => {
                self.pack_collection_picked(path);
            }
            (Pending::PackageCollection(pending), Answer::Path(Some(path))) => {
                self.package_path_picked(pending, path);
            }
            (Pending::OpenCollection, Answer::Path(Some(path))) => {
                self.open_collection_picked(&path);
            }
            (Pending::CollectionMaps, Answer::Paths(paths)) => {
                self.collection_maps_picked(paths);
            }
            (Pending::LocateMap(from), Answer::Path(Some(to))) => {
                self.collection_map_located(&from, to);
            }
            (Pending::Restore(queue), Answer::Restore(restore)) => {
                self.restore_answered(queue, restore);
            }
            (Pending::ShrinkMap(shrink), Answer::ShrinkMap(agreed)) => {
                self.shrink_answered(shrink, agreed);
            }
            (Pending::RemoveTerrain, Answer::RemoveTerrain(agreed)) => {
                self.remove_terrain_answered(agreed);
            }
            (Pending::ExportPath(pending), Answer::Path(Some(path))) => {
                self.export_path_picked(pending, path);
            }
            (Pending::ExportReplace(pending), Answer::ReplaceFiles(replace)) => {
                self.export_replace_answered(pending, replace);
            }
            (Pending::PackChanges(then), Answer::SaveChanges(choice)) => {
                self.pack_changes_answered(then, choice, cx);
            }
            (Pending::PackOpen, Answer::Path(Some(path))) => self.pack_open_picked(path),
            (Pending::PackImages, Answer::Paths(paths)) => self.pack_images_picked(paths),
            (Pending::PackFolder, Answer::Path(Some(folder))) => {
                self.pack_images_picked(vec![folder]);
            }
            (Pending::PackPath(format, import), Answer::Path(Some(path))) => {
                self.pack_path_picked(path, format, import);
            }
            (Pending::PackPath(..), _) => self.pack_not_saved(),
            (Pending::ImportPaths, Answer::Paths(paths)) => {
                self.import_picked(paths);
            }
            (Pending::ImportFolder, Answer::Path(Some(folder))) => {
                self.import_picked(vec![folder]);
            }
            (Pending::ImportRestricted(paths), Answer::ImportRestricted(import)) => {
                self.import_restricted_answered(paths, import);
            }
            (Pending::ModPaths, Answer::Paths(paths)) => self.mods_picked(paths),
            (Pending::InstallMod(request), Answer::InstallMod(install)) => {
                self.install_mod_answered(request, install, cx);
            }
            (Pending::PrintMap, Answer::Path(Some(path))) => self.print_map_picked(path),
            (Pending::PortalMap, Answer::Path(Some(path))) => self.portal_map_picked(&path),
            (Pending::PrintPath, Answer::Path(Some(path))) => self.print_path_picked(path),
            (Pending::SendScene(check), Answer::SendScene(send)) => {
                self.send_scene_answered(*check, send);
            }
            // Cancelled: nothing is sent.
            (Pending::SendScene(check), _) => self.send_scene_answered(*check, false),
            // Cancelled, or an answer to another question: nothing happens.
            _ => {}
        }
    }
}

#[cfg(test)]
mod collections_tests;
#[cfg(test)]
mod commands_tests;
#[cfg(test)]
mod drawing_tests;
#[cfg(test)]
mod edit_tests;
#[cfg(test)]
mod hosting_tests;
#[cfg(test)]
mod job_tests;
#[cfg(test)]
mod levels_tests;
#[cfg(test)]
mod library_tests;
#[cfg(test)]
mod mods_tests;
#[cfg(test)]
mod pack_tests;
#[cfg(test)]
mod package_tests;
#[cfg(test)]
mod print_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tool_tests;
#[cfg(test)]
mod vtt_tests;
/// The session moves between threads: Android draws on its GL thread and
/// takes intents on its main thread (ADR-0106).
const _: fn() = || {
    fn send<T: Send>() {}
    send::<Session>();
};
