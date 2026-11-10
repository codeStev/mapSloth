//! Published plugin surface of MapSloth: Tool, Exporter, Importer, AssetSource.
//!
//! Built-in features implement these traits too (ADR-0007). Implementors are
//! named after the trait (`docs/architecture/naming.adl`). Methods are designed
//! with the milestones that use them.

use std::{fmt, path::Path};

use mapsloth_application::{
    bake::Baked,
    ports::{AssetLibrary, IdGenerator},
};
use mapsloth_domain::scene::Scene;

/// An interactive editing tool (select, place, wall, …). Named `*Tool`.
pub trait Tool {}

/// Why an export failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportError {
    /// Writing the file(s) failed.
    Io(String),
    /// Encoding the image or data failed.
    Encode(String),
}

impl fmt::Display for ExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "could not write the export: {e}"),
            Self::Encode(e) => write!(f, "could not encode the export: {e}"),
        }
    }
}

impl std::error::Error for ExportError {}

/// Writes a scene to a target format (image, UVTT, Foundry, …), together
/// with its baked image. Named `*Exporter`.
pub trait Exporter: Send + Sync {
    /// Display name, e.g. `Universal VTT`.
    fn name(&self) -> &str;

    /// File extension of the main output file, without the dot.
    fn extension(&self) -> &str;

    /// Writes `scene` and `baked` to `path` (and files next to it, if the
    /// format needs them).
    fn export(&self, scene: &Scene, baked: &Baked, path: &Path) -> Result<(), ExportError>;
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
