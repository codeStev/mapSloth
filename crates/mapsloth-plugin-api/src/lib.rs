//! Published plugin surface of MapSloth: Tool, Service, Exporter, MapPackager, PrintWriter,
//! VttLink, Importer, ModRuntime, MapCommand
//! (AssetSource to come).
//!
//! Built-in features implement these traits too (ADR-0007). Implementors are
//! named after the trait (`docs/architecture/naming.adl`). Methods are designed
//! with the milestones that use them.

mod export;
mod link;
mod mods;
mod package;
mod print;
mod service;
mod tool;

pub use export::*;
pub use link::*;
pub use mods::*;
pub use package::*;
pub use print::*;
pub use service::*;
pub use tool::*;

use std::{
    fmt,
    path::{Path, PathBuf},
    sync::Arc,
};

use mapsloth_application::{
    bake::BakeError,
    bake::{DrawnByVtt, LevelBake, SeparateArt},
    ports::{AssetLibrary, IdGenerator},
    progress::Cancelled,
};
use mapsloth_domain::scene::Scene;

/// Why an export failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportError {
    /// Writing the file(s) failed.
    Io(String),
    /// Encoding the image or data failed.
    Encode(String),
    /// Baking a part of the map failed.
    Bake(String),
    /// The user stopped it.
    Cancelled,
}

impl From<Cancelled> for ExportError {
    fn from(_: Cancelled) -> Self {
        Self::Cancelled
    }
}

impl From<BakeError> for ExportError {
    fn from(e: BakeError) -> Self {
        match e {
            BakeError::Cancelled => Self::Cancelled,
            e => Self::Bake(e.to_string()),
        }
    }
}

impl fmt::Display for ExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "could not write the export: {e}"),
            Self::Encode(e) => write!(f, "could not encode the export: {e}"),
            Self::Bake(e) => write!(f, "could not bake the map: {e}"),
            Self::Cancelled => Cancelled.fmt(f),
        }
    }
}

impl std::error::Error for ExportError {}

/// What a format takes into the VTT as data, besides the images (shown
/// in the export summary).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VttData {
    /// Walls block sight and movement.
    pub walls: bool,
    /// Doors and windows open and close.
    pub doors: bool,
    /// Lights light the scene.
    pub lights: bool,
    /// Directional lights keep their beam (else they shine all around).
    pub light_directions: bool,
    /// Stairs and other portals between levels move tokens.
    pub stairs: bool,
    /// Objects on tile layers become tiles of their own (else they are
    /// baked into the image, ADR-0084).
    pub tiles: bool,
}

/// Writes a scene to a target format (image, UVTT, Foundry, …), together
/// with its baked image. Named `*Exporter`.
pub trait Exporter: Send + Sync {
    /// Display name, e.g. `Universal VTT`.
    fn name(&self) -> &str;

    /// File extension of the main output file, without the dot.
    fn extension(&self) -> &str;

    /// Writes `scene` with its baked levels (bottom first) to `path`, and
    /// files next to it if the format needs them (e.g. one per level). The
    /// folder is there ([`ExportJob::run`] makes it).
    fn export(&self, scene: &Scene, levels: &[LevelBake], path: &Path) -> Result<(), ExportError>;

    /// The same exporter writing its images as `images` (ADR-0118);
    /// `None` (the default): the format leaves no choice.
    fn with_images(&self, _images: ImageFormat) -> Option<Arc<dyn Exporter>> {
        None
    }

    /// Every file [`export`](Self::export) would write for `scene` at
    /// `path`, known before baking, so none is replaced without asking.
    /// The default is `path` alone; formats writing more files list them.
    fn files(&self, _scene: &Scene, path: &Path) -> Vec<PathBuf> {
        vec![path.to_path_buf()]
    }

    /// Where a copy of the map file goes beside an export to `path`, so
    /// the exported scene always comes with the map it was made from
    /// (ADR-0096); `None` (the default): no copy. The exporter doesn't
    /// write it: [`ExportJob::run`] saves the map there.
    fn map_copy(&self, _path: &Path) -> Option<PathBuf> {
        None
    }

    /// Whether the format wants each level split into a background and a
    /// foreground (layers from the first Overhead/GM one on), levels above
    /// the ground transparent (ADR-0044); else one opaque image per level.
    fn split_overhead(&self) -> bool {
        false
    }

    /// What the format takes into the VTT besides the images; the default
    /// is nothing (an image format).
    fn vtt_data(&self) -> VttData {
        VttData::default()
    }

    /// Whether the VTT draws and animates door images itself (ADR-0066):
    /// then the levels are baked without the doors it draws
    /// ([`animated`](mapsloth_application::bake::animated)) and their
    /// images come to [`export_separate`](Self::export_separate).
    fn animates_doors(&self) -> bool {
        false
    }

    /// Whether the VTT has tiles (ADR-0084): then objects on tile layers
    /// ([`sends_tiles`](mapsloth_application::tiles::sends_tiles)) are
    /// left out of the levels and come to
    /// [`export_separate`](Self::export_separate) as tiles.
    fn takes_tiles(&self) -> bool {
        false
    }

    /// What the VTT draws itself, for [`for_export`](mapsloth_application::bake::for_export).
    fn drawn_by_vtt(&self) -> DrawnByVtt {
        DrawnByVtt {
            doors: self.animates_doors(),
            tiles: self.takes_tiles(),
        }
    }

    /// [`export`](Self::export) with what the VTT draws itself: door
    /// images and tiles (empty unless [`drawn_by_vtt`](Self::drawn_by_vtt)
    /// asks for them).
    fn export_separate(
        &self,
        scene: &Scene,
        levels: &[LevelBake],
        _art: &SeparateArt,
        path: &Path,
    ) -> Result<(), ExportError> {
        self.export(scene, levels, path)
    }
}

/// How an exporter writes its images (ADR-0118).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    /// Read everywhere, the largest.
    #[default]
    Png,
    /// Lossless.
    WebP,
    /// A fifth of a PNG's size, with a little loss; see-through images
    /// are WebP.
    Jpeg,
}

impl ImageFormat {
    /// Every format, in menu order.
    pub const ALL: [Self; 3] = [Self::Png, Self::WebP, Self::Jpeg];

    /// Its name in a menu.
    pub fn label(self) -> &'static str {
        match self {
            Self::Png => "PNG (read everywhere)",
            Self::WebP => "WebP (smaller, no loss)",
            Self::Jpeg => "JPEG (smallest, slight loss)",
        }
    }

    /// Its files' extension, without the dot.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::WebP => "webp",
            Self::Jpeg => "jpg",
        }
    }
}

/// A map read from another tool, with notes on what couldn't be taken over.
#[derive(Debug, Clone)]
pub struct Imported {
    /// The converted map.
    pub scene: Scene,
    /// What was left out or approximated, for the user.
    pub warnings: Vec<String>,
}

/// Why a map couldn't be imported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportError {
    /// Reading the file failed.
    Io(String),
    /// The file isn't a map this importer understands.
    Invalid(String),
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "could not read the map: {e}"),
            Self::Invalid(e) => write!(f, "not a map this importer understands: {e}"),
        }
    }
}

impl std::error::Error for ImportError {}

/// Reads maps from other tools into MapSloth. Named `*Importer`.
pub trait Importer: Send + Sync {
    /// Display name, e.g. `Dungeondraft map`.
    fn name(&self) -> &str;

    /// File extension it reads, without the dot.
    fn extension(&self) -> &str;

    /// Converts the map at `path`; asset references are resolved in
    /// `library`, new ids come from `ids`.
    fn import(
        &self,
        path: &Path,
        ids: &mut dyn IdGenerator,
        library: &dyn AssetLibrary,
    ) -> Result<Imported, ImportError>;
}
