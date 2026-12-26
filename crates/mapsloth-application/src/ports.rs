//! Driven ports: traits the application needs, implemented by adapters.
//! Implementors are named after their port (`docs/architecture/naming.adl`).
//! Methods are designed with the milestones that use them.

use std::{
    ffi::{CStr, c_void},
    fmt,
    path::{Path, PathBuf},
    sync::Arc,
};

use mapsloth_domain::{
    collection::Collection,
    color::Color,
    geometry::Point,
    id::ObjectId,
    scene::{ContentHash, PLACEHOLDER_SIZE, Scene},
};

use crate::{
    art::DoorPreview,
    camera::Camera,
    progress::{Cancelled, Progress},
};

/// A stored map, as a folder lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredMap {
    /// Where it is.
    pub path: PathBuf,
    /// When it was last written, in seconds since the Unix epoch.
    pub modified: u64,
}

/// Loads and saves scenes (implemented by `mapsloth-adapter-file`).
pub trait SceneRepository: Send + Sync {
    /// The maps stored directly in `dir` (an empty list if it doesn't exist).
    fn list(&self, dir: &Path) -> Result<Vec<StoredMap>, RepositoryError>;

    /// Reads the scene stored at `path`.
    fn load(&self, path: &Path) -> Result<Scene, RepositoryError>;

    /// Stores `scene` at `path`, replacing what's there only once the new
    /// content is complete.
    fn save(&self, scene: &Scene, path: &Path) -> Result<(), RepositoryError>;
}

/// Keeps map collections (ADR-0119), implemented by `mapsloth-adapter-file`.
/// The maps' files are absolute in the domain; how the store writes them
/// is its own business.
pub trait CollectionStore: Send + Sync {
    /// Reads the collection stored at `path`.
    fn load(&self, path: &Path) -> Result<Collection, RepositoryError>;

    /// Stores `collection` at `path`, replacing what's there only once the
    /// new content is complete.
    fn save(&self, collection: &Collection, path: &Path) -> Result<(), RepositoryError>;

    /// Writes `collection`, kept at `path`, with its maps as one file `to`
    /// (ADR-0120); how many maps weren't there and were left out.
    fn pack(
        &self,
        collection: &Collection,
        path: &Path,
        to: &Path,
    ) -> Result<usize, RepositoryError>;

    /// Unpacks the packed collection in `path` into a new folder beside it;
    /// the collection's file there. `None` if it isn't packed.
    fn unpack(&self, path: &Path) -> Result<Option<PathBuf>, RepositoryError>;

    /// Whether there is a file at `path` (a map moved away is missing).
    fn exists(&self, path: &Path) -> bool;
}

/// A recovery copy of a document with unsaved changes (autosave).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recovery {
    /// Identifies the document (stable across saves).
    pub key: String,
    /// The map's name.
    pub name: String,
    /// Where the document was stored, if anywhere.
    pub original: Option<PathBuf>,
    /// When the copy was written, in seconds since the Unix epoch.
    pub saved_at: u64,
}

/// Keeps recovery copies of unsaved documents (implemented by
/// `mapsloth-adapter-file`, ADR-0029).
pub trait RecoveryStore: Send {
    /// Stores (or replaces) the copy for `key`.
    fn store(
        &self,
        key: &str,
        original: Option<&Path>,
        scene: &Scene,
    ) -> Result<(), RepositoryError>;

    /// All copies, newest first.
    fn list(&self) -> Result<Vec<Recovery>, RepositoryError>;

    /// The scene of copy `key`.
    fn load(&self, key: &str) -> Result<Scene, RepositoryError>;

    /// Deletes copy `key` (no error if there is none).
    fn remove(&self, key: &str) -> Result<(), RepositoryError>;
}

/// A stored prefab: its key in the store and its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrefabInfo {
    /// Identifies the prefab in the store.
    pub key: String,
    /// Shown in the prefab list.
    pub name: String,
}

/// Keeps prefabs: small scenes of objects (and their lights) around the
/// origin, stamped into maps (implemented by `mapsloth-adapter-file`,
/// ADR-0034).
pub trait PrefabStore: Send + Sync {
    /// Stores `prefab` (replacing one with the same scene id) and returns its key.
    fn save(&self, prefab: &Scene) -> Result<String, RepositoryError>;

    /// All prefabs, by name.
    fn list(&self) -> Result<Vec<PrefabInfo>, RepositoryError>;

    /// The prefab stored under `key`.
    fn load(&self, key: &str) -> Result<Scene, RepositoryError>;

    /// Deletes prefab `key` (no error if there is none).
    fn remove(&self, key: &str) -> Result<(), RepositoryError>;
}

/// One store shared by several users (e.g. the tools that save and that
/// stamp prefabs).
impl<T: PrefabStore + ?Sized> PrefabStore for std::sync::Arc<T> {
    fn save(&self, prefab: &Scene) -> Result<String, RepositoryError> {
        (**self).save(prefab)
    }

    fn list(&self) -> Result<Vec<PrefabInfo>, RepositoryError> {
        (**self).list()
    }

    fn load(&self, key: &str) -> Result<Scene, RepositoryError> {
        (**self).load(key)
    }

    fn remove(&self, key: &str) -> Result<(), RepositoryError> {
        (**self).remove(key)
    }
}

/// Why a scene could not be loaded or saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepositoryError {
    /// Nothing is stored at the given location.
    NotFound,
    /// Reading or writing failed.
    Io(String),
    /// The stored data is damaged or doesn't match the format.
    Invalid(String),
    /// The data was written by an incompatible (e.g. newer major) version.
    UnsupportedVersion(String),
}

impl fmt::Display for RepositoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => write!(f, "file not found"),
            Self::Io(e) => write!(f, "could not read or write the file: {e}"),
            Self::Invalid(e) => write!(f, "the file is damaged or invalid: {e}"),
            Self::UnsupportedVersion(v) => {
                write!(f, "the file was written by an incompatible version ({v})")
            }
        }
    }
}

impl std::error::Error for RepositoryError {}

/// Creates new, unique ids (random UUIDs in production, a counter in tests).
pub trait IdGenerator: Send {
    /// A new id that has never been returned before.
    fn next_id(&mut self) -> u128;
}

/// Deterministic [`IdGenerator`] counting up from 1. For tests and tools.
#[derive(Debug, Default)]
pub struct SequentialIdGenerator {
    last: u128,
}

impl IdGenerator for SequentialIdGenerator {
    fn next_id(&mut self) -> u128 {
        self.last += 1;
        self.last
    }
}

/// Everything the viewport needs to draw one frame.
#[derive(Clone, Copy)]
pub struct ViewportFrame<'a> {
    /// The scene to draw.
    pub scene: &'a Scene,
    /// Identifies the scene state: (document generation, editor revision).
    /// Unchanged means nothing in the scene changed since the last frame.
    pub scene_state: (u64, u64),
    /// Selected objects (drawn with an outline).
    pub selection: &'a [ObjectId],
    /// Changes whenever the selection changes.
    pub selection_state: u64,
    /// Asset sizes and pixels.
    pub assets: &'a dyn AssetLookup,
    /// Current view.
    pub camera: Camera,
    /// Viewport size in logical pixels.
    pub size: Point,
    /// Whether to draw the light preview.
    pub light_preview: bool,
    /// Which of the editor's marks to draw; none shows the map as it will
    /// look.
    pub marks: Marks,
    /// Vision preview: what can be seen from this point (the rest is
    /// darkened); `None` = off.
    pub vision_from: Option<Point>,
    /// Viewport rectangle in physical pixels: x, y (from the bottom-left of
    /// the window, OpenGL convention), width, height.
    pub rect_px: [i32; 4],
    /// The levels below the current one, drawn under it; `None` = none.
    pub underlay: Option<Underlay<'a>>,
    /// What is drawn around the map: the UI theme's ground (ADR-0063; the
    /// map itself doesn't follow the theme).
    pub backdrop: Color,
    /// A door shown part-way open (previewing its opening, ADR-0069).
    pub door_preview: Option<DoorPreview>,
}

/// The editor's marks drawn on top of the map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Marks {
    /// Wall lines and their points, and doors.
    pub walls: bool,
    /// Light markers.
    pub lights: bool,
}

impl Marks {
    /// Every mark.
    pub const ALL: Self = Self {
        walls: true,
        lights: true,
    };
}

/// An image of the levels below the current one, covering the map area.
#[derive(Debug, Clone, Copy)]
pub struct Underlay<'a> {
    /// RGBA, straight alpha.
    pub image: &'a DecodedImage,
    /// Changes whenever the image changes.
    pub revision: u64,
}

/// Draws the map (implemented by `mapsloth-render`). The UI owns the GPU
/// context and calls these methods while it is current.
///
/// The context hand-off is OpenGL-specific by design (ADR-0014).
pub trait Viewport {
    /// The GPU context exists. `get_proc_address` resolves OpenGL functions.
    fn init(
        &mut self,
        get_proc_address: &dyn Fn(&CStr) -> *const c_void,
    ) -> Result<(), ViewportError>;

    /// Draws one frame into `frame.rect_px` of the current framebuffer.
    /// Returns `true` if another frame is needed soon (e.g. more textures
    /// are ready to upload than one frame allows).
    fn render(&mut self, frame: &ViewportFrame) -> bool;

    /// The GPU context is about to go away; release GPU resources.
    fn release(&mut self);
}

/// Why the map renderer could not be set up.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ViewportError {
    /// A shader did not compile or link: the graphics driver lacks a
    /// feature the renderer needs (driver log attached).
    Shader(String),
    /// Creating GPU resources (buffers, textures) failed.
    Resources(String),
}

impl fmt::Display for ViewportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Shader(log) => write!(f, "the graphics driver rejected a shader: {log}"),
            Self::Resources(e) => write!(f, "could not create GPU resources: {e}"),
        }
    }
}

impl std::error::Error for ViewportError {}

/// An imported asset pack (or folder of images).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackInfo {
    /// Stable id, e.g. a Dungeondraft pack id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Pack version, e.g. `3.16`.
    pub version: String,
    /// Author or publisher.
    pub author: String,
    /// Number of assets in the pack.
    pub assets: usize,
    /// Where the pack was imported from.
    pub source: PathBuf,
}

/// One asset as listed by the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetSummary {
    /// Content hash: how maps reference the asset.
    pub hash: ContentHash,
    /// Display name (file name without extension).
    pub name: String,
    /// Kind, e.g. `objects`, `terrain`, `walls`, `paths`.
    pub category: String,
    /// Id of the pack it was found in.
    pub pack: String,
    /// Pixel size.
    pub width: u32,
    /// Pixel size.
    pub height: u32,
    /// Has a red mask that can be recolored (Dungeondraft's "Colorable" tag).
    pub colorable: bool,
    /// Hangs on walls (sconces, banners, wall decorations), judging by its tags.
    pub wall_mounted: bool,
    /// A grey texture meant to be tinted (multiplied) with a color, like
    /// Dungeondraft's patterns in a `colorable` folder.
    pub tintable: bool,
}

/// Where an asset is stored on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetLocation {
    /// Id of the pack it is in.
    pub pack: String,
    /// The pack's display name.
    pub pack_name: String,
    /// The file on disk (absolute where it can be resolved): the image
    /// itself for a folder of images, the pack file for a packed one.
    pub file: PathBuf,
    /// For an asset inside a pack file: its path in there, e.g.
    /// `textures/objects/Barrel.webp`.
    pub inside: Option<String>,
}

/// What to list: all words of `text` must occur in the name, path or tags.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AssetQuery {
    /// Search words (case-insensitive); empty = everything.
    pub text: String,
    /// Only this category, if set.
    pub category: Option<String>,
    /// Only assets of this pack (id), if set.
    pub pack: Option<String>,
    /// Only assets with at least one of these tags, where a tag set's name
    /// (e.g. "[FA] Clutter") stands for all of its tags; empty = any.
    pub tags: Vec<String>,
    /// Skip this many results (paging).
    pub offset: usize,
    /// Return at most this many results.
    pub limit: usize,
}

/// A value of a browse filter and how many assets match with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FacetCount {
    /// Filter value: category name, pack id or tag.
    pub value: String,
    /// Display label (e.g. the pack name).
    pub label: String,
    /// Matching assets.
    pub count: usize,
}

/// A named group of tags (Dungeondraft tag set, e.g. "[FA] Decor").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagSet {
    /// Set name.
    pub name: String,
    /// Assets with any of the set's tags.
    pub count: usize,
    /// The set's tags that match anything, by name.
    pub tags: Vec<FacetCount>,
}

/// Counts for browsing the library, under a query's text search. Each
/// dimension ignores its own filter, so other values stay selectable.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AssetFacets {
    /// Categories (objects, terrain, walls, …).
    pub categories: Vec<FacetCount>,
    /// Packs, by name.
    pub packs: Vec<FacetCount>,
    /// Tag sets with their tags, by name.
    pub tag_sets: Vec<TagSet>,
    /// All tags, by name.
    pub tags: Vec<FacetCount>,
}

/// Outcome of an import.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportReport {
    /// The imported pack.
    pub pack: PackInfo,
    /// Assets whose content was new to the library.
    pub new_assets: usize,
    /// `true` if this pack version was already imported (nothing changed).
    pub already_imported: bool,
}

/// Why an asset operation failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssetError {
    /// The asset isn't in the library.
    UnknownAsset(ContentHash),
    /// The file the asset lives in was moved or deleted; re-import the pack.
    SourceMissing {
        /// Pack id.
        pack: String,
        /// Expected location.
        path: PathBuf,
    },
    /// The source isn't a supported pack or is damaged.
    Invalid(String),
    /// Reading files failed.
    Io(String),
    /// The library's index failed.
    Index(String),
    /// The user stopped it.
    Cancelled,
}

impl From<Cancelled> for AssetError {
    fn from(_: Cancelled) -> Self {
        Self::Cancelled
    }
}

impl fmt::Display for AssetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownAsset(h) => write!(f, "asset {} is not in the library", h.as_str()),
            Self::SourceMissing { pack, path } => {
                write!(
                    f,
                    "pack {pack} is no longer at {}; import it again",
                    path.display()
                )
            }
            Self::Invalid(e) => write!(f, "not a supported asset pack: {e}"),
            Self::Io(e) => write!(f, "could not read asset files: {e}"),
            Self::Index(e) => write!(f, "asset index error: {e}"),
            Self::Cancelled => Cancelled.fmt(f),
        }
    }
}

impl std::error::Error for AssetError {}

/// The user's asset library: imported packs and the assets in them
/// (implemented by `mapsloth-adapter-assets`, ADR-0009, ADR-0023).
pub trait AssetLibrary: Send {
    /// Imports a `.dungeondraft_pack` file or a folder of images.
    /// `progress(done, total)` is called while assets are hashed; stopped
    /// by it, nothing of this source is kept.
    fn import(
        &mut self,
        source: &Path,
        progress: &mut Progress<'_>,
    ) -> Result<ImportReport, AssetError>;

    /// All imported packs.
    fn packs(&self) -> Result<Vec<PackInfo>, AssetError>;

    /// The pack's name if its author asks other mapping software not to
    /// read it (Dungeondraft's `allow_3rd_party_mapping_software_to_read:
    /// false`). Informational only: imports are never refused (ADR-0031).
    fn denies_third_party(&self, source: &Path) -> Result<Option<String>, AssetError>;

    /// Assets matching `query`: with search words, most relevant first;
    /// without, ordered by name.
    fn search(&self, query: &AssetQuery) -> Result<Vec<AssetSummary>, AssetError>;

    /// Number of assets matching `query` (ignoring offset and limit).
    fn count(&self, query: &AssetQuery) -> Result<usize, AssetError>;

    /// Category, pack and tag counts for browsing, under `query`.
    fn facets(&self, query: &AssetQuery) -> Result<AssetFacets, AssetError>;

    /// The asset with `hash`, if it's in the library.
    fn asset(&self, hash: &ContentHash) -> Result<Option<AssetSummary>, AssetError>;

    /// The asset stored at `path` (relative to the pack, e.g.
    /// `textures/objects/Barrel.webp`) in pack `pack`, if imported. If no
    /// file has exactly that name, one with the same name and another
    /// image extension is accepted (packs mix `.png` and `.webp` names).
    fn find(&self, pack: &str, path: &str) -> Result<Option<ContentHash>, AssetError>;

    /// The asset's file content (PNG, WebP or JPEG bytes).
    fn read(&self, hash: &ContentHash) -> Result<Vec<u8>, AssetError>;

    /// Where the asset is stored on disk: one entry per pack it is in
    /// (the same image may come with several), none if it isn't imported.
    fn locations(&self, hash: &ContentHash) -> Result<Vec<AssetLocation>, AssetError>;

    /// The end piece a pack has for wall texture `hash` (ADR-0133): the
    /// image beside it called `<its name>_end`.
    fn wall_end(&self, _hash: &ContentHash) -> Result<Option<ContentHash>, AssetError> {
        Ok(None)
    }
}

/// Decoded pixels: RGBA with straight alpha, row by row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedImage {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width * height * 4` bytes.
    pub rgba: Vec<u8>,
}

/// Decodes asset images; safe to call from several threads at once
/// (implemented by `mapsloth-adapter-assets`).
pub trait AssetImages: Send + Sync {
    /// The asset's pixels, downscaled so neither side exceeds `max_side`.
    fn decode(&self, hash: &ContentHash, max_side: u32) -> Result<DecodedImage, AssetError>;
}

/// Pixels per grid cell of asset images (the Dungeondraft and Forgotten
/// Adventures convention): a 256 × 512 image covers 1 × 2 cells at scale 1.
pub const ASSET_PIXELS_PER_CELL: f64 = 256.0;

/// What drawing and hit-testing need to know about assets.
pub trait AssetLookup {
    /// Size of the asset at scale 1 in grid cells; the placeholder size if
    /// the asset isn't in the library.
    fn base_size(&self, hash: &ContentHash) -> Point;

    /// The asset's pixels for drawing, if decoded; requests them otherwise.
    fn texture(&self, hash: &ContentHash) -> Option<Arc<DecodedImage>>;

    /// Whether the asset's red mask can be recolored.
    fn colorable(&self, hash: &ContentHash) -> bool;

    /// The asset's display name, if known (e.g. to name what a paint
    /// sheet lies on); empty by default.
    fn name(&self, _hash: &ContentHash) -> String {
        String::new()
    }

    /// Whether the asset hangs on walls (snaps flush to them).
    fn wall_mounted(&self, _hash: &ContentHash) -> bool {
        false
    }

    /// The end piece of wall texture `hash`, if its pack has one
    /// (ADR-0133).
    fn wall_end(&self, _hash: &ContentHash) -> Option<ContentHash> {
        None
    }

    /// The asset's pixels like [`AssetLookup::texture`], but up to
    /// `max_side` pixels a side: for textures repeated over the map, whose
    /// details [`AssetLookup::texture`] would lose.
    fn detailed_texture(&self, hash: &ContentHash, _max_side: u32) -> Option<Arc<DecodedImage>> {
        self.texture(hash)
    }

    /// Whether the asset is a grey texture meant to be tinted.
    fn tintable(&self, _hash: &ContentHash) -> bool {
        false
    }
}

/// [`AssetLookup`] without a library: every asset is a placeholder.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoAssets;

impl AssetLookup for NoAssets {
    fn base_size(&self, _: &ContentHash) -> Point {
        PLACEHOLDER_SIZE
    }

    fn texture(&self, _: &ContentHash) -> Option<Arc<DecodedImage>> {
        None
    }

    fn colorable(&self, _: &ContentHash) -> bool {
        false
    }
}
