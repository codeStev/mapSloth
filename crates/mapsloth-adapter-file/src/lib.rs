//! Driven adapter: SceneRepository backed by sloth-format (.slothmap files),
//! the autosave recovery store, the prefab store and the settings file.

mod mapping;
mod prefabs;
mod recovery;
mod settings;

use std::path::Path;

use mapsloth_application::ports::{RepositoryError, SceneRepository};
use mapsloth_domain::scene::Scene;
pub use prefabs::FilePrefabStore;
pub use recovery::FileRecoveryStore;
pub use settings::FileSettingsStore;
use sloth_format::{FormatError, read_map_file, write_map_file};

/// Stores scenes as `.slothmap` files (ADR-0003, ADR-0020).
#[derive(Debug, Default, Clone, Copy)]
pub struct FileSceneRepository;

impl SceneRepository for FileSceneRepository {
    fn load(&self, path: &Path) -> Result<Scene, RepositoryError> {
        let doc = read_map_file(path).map_err(error)?;
        mapping::to_domain(doc).map_err(RepositoryError::Invalid)
    }

    fn save(&self, scene: &Scene, path: &Path) -> Result<(), RepositoryError> {
        let doc = mapping::to_document(scene).map_err(RepositoryError::Invalid)?;
        write_map_file(path, &doc).map_err(error)
    }
}

fn error(e: FormatError) -> RepositoryError {
    match e {
        FormatError::Io(e) if e.kind() == std::io::ErrorKind::NotFound => RepositoryError::NotFound,
        FormatError::Io(e) => RepositoryError::Io(e.to_string()),
        FormatError::UnsupportedVersion(v) => RepositoryError::UnsupportedVersion(v),
        other => RepositoryError::Invalid(other.to_string()),
    }
}
