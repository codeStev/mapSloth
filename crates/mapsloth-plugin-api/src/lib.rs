//! Published plugin surface of MapSloth: Tool, Service, Exporter, Importer (AssetSource to come).
//!
//! Built-in features implement these traits too (ADR-0007). Implementors are
//! named after the trait (`docs/architecture/naming.adl`). Methods are designed
//! with the milestones that use them.

mod service;
mod tool;

pub use service::*;
pub use tool::*;

use std::{
    fmt,
    path::{Path, PathBuf},
};

use mapsloth_application::{
    bake::LevelBake,
    ports::{AssetLibrary, IdGenerator},
};
use mapsloth_domain::scene::Scene;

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

    /// Writes `scene` with its baked levels (bottom first) to `path`, and
    /// files next to it if the format needs them (e.g. one per level).
    fn export(&self, scene: &Scene, levels: &[LevelBake], path: &Path) -> Result<(), ExportError>;

    /// Whether the format wants each level split into a background and a
    /// foreground (layers from the first Overhead/GM one on), levels above
    /// the ground transparent (ADR-0044); else one opaque image per level.
    fn split_overhead(&self) -> bool {
        false
    }
}

/// Where an export to the chosen file `chosen` goes: into a folder of the
/// file's name next to it (`exports/village.json` →
/// `exports/village/village.json`), so each export keeps its files
/// together. A file chosen inside such a folder already stays there.
pub fn export_path(chosen: &Path) -> PathBuf {
    let (Some(dir), Some(stem), Some(name)) =
        (chosen.parent(), chosen.file_stem(), chosen.file_name())
    else {
        return chosen.to_path_buf();
    };
    if dir.file_name() == Some(stem) {
        return chosen.to_path_buf();
    }
    dir.join(stem).join(name)
}

/// The file for level `index` when exporting `levels` to `path`: `path`
/// itself for a single level, else `<stem>-<level name>.<ext>` next to it.
pub fn level_path(path: &Path, levels: &[LevelBake], index: usize) -> PathBuf {
    if levels.len() <= 1 {
        return path.to_path_buf();
    }
    let stem = path
        .file_stem()
        .map_or_else(|| "map".into(), |s| s.to_string_lossy().into_owned());
    let name: String = levels
        .get(index)
        .map(|l| l.info.name.as_str())
        .unwrap_or("level")
        .chars()
        .map(|c| {
            if c.is_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let name = name.trim_matches('-');
    let name = if name.is_empty() {
        format!("level-{}", index + 1)
    } else {
        format!("{}-{name}", index + 1)
    };
    let ext = path.extension().map(|e| e.to_string_lossy().into_owned());
    let file = match ext {
        Some(ext) => format!("{stem}-{name}.{ext}"),
        None => format!("{stem}-{name}"),
    };
    path.with_file_name(file)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_export_gets_a_folder_of_its_name() {
        assert_eq!(
            export_path(Path::new("/maps/exports/village.json")),
            Path::new("/maps/exports/village/village.json")
        );
        assert_eq!(
            export_path(Path::new("/maps/exports/village/village.json")),
            Path::new("/maps/exports/village/village.json"),
            "exporting again into the folder doesn't nest"
        );
    }
}
