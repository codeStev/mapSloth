//! Driven adapter: SceneRepository backed by sloth-format (.slothmap files),
//! map collections, the autosave recovery store, the prefab store, the settings file and
//! secrets (the system's password store, ADR-0078).

mod collections;
mod mapping;
mod prefabs;
mod recovery;
mod secrets;
mod settings;

use std::{path::Path, time::UNIX_EPOCH};

pub use collections::FileCollectionStore;
use mapsloth_application::ports::{RepositoryError, SceneRepository, StoredMap};
use mapsloth_domain::scene::Scene;
pub use prefabs::FilePrefabStore;
pub use recovery::FileRecoveryStore;
pub use secrets::SystemSecretStore;
pub use settings::FileSettingsStore;
use sloth_format::{FormatError, read_map_file, write_map_file};

/// Stores scenes as `.slothmap` files (ADR-0003, ADR-0020).
#[derive(Debug, Default, Clone, Copy)]
pub struct FileSceneRepository;

/// The extension of map files.
const MAP_EXTENSION: &str = "slothmap";

impl SceneRepository for FileSceneRepository {
    fn list(&self, dir: &Path) -> Result<Vec<StoredMap>, RepositoryError> {
        let entries = match std::fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(RepositoryError::Io(e.to_string())),
        };
        let mut maps: Vec<StoredMap> = entries
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == MAP_EXTENSION))
            .map(|path| {
                let modified = std::fs::metadata(&path)
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_secs());
                StoredMap { path, modified }
            })
            .collect();
        maps.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(maps)
    }

    fn load(&self, path: &Path) -> Result<Scene, RepositoryError> {
        let doc = read_map_file(path).map_err(error)?;
        mapping::to_domain(doc).map_err(RepositoryError::Invalid)
    }

    fn save(&self, scene: &Scene, path: &Path) -> Result<(), RepositoryError> {
        let doc = mapping::to_document(scene).map_err(RepositoryError::Invalid)?;
        write_map_file(path, &doc).map_err(error)
    }
}

/// Writes `content` to `path` so that a crash in between leaves the old
/// file or the new one, never half of it: a temporary file next to `path`
/// is renamed over it.
fn write_atomically(path: &Path, content: &str) -> std::io::Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    let tmp = path.with_file_name(name);
    let written = std::fs::write(&tmp, content).and_then(|()| std::fs::rename(&tmp, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

fn error(e: FormatError) -> RepositoryError {
    match e {
        FormatError::Io(e) if e.kind() == std::io::ErrorKind::NotFound => RepositoryError::NotFound,
        FormatError::Io(e) => RepositoryError::Io(e.to_string()),
        unwritable @ FormatError::Unwritable(_) => RepositoryError::Io(unwritable.to_string()),
        FormatError::UnsupportedVersion(v) => RepositoryError::UnsupportedVersion(v),
        other => RepositoryError::Invalid(other.to_string()),
    }
}
