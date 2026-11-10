//! Prefabs (ADR-0034): one `<scene id>.slothprefab` per prefab in a
//! directory, in the map file format.

use std::{fs, path::PathBuf};

use mapsloth_application::ports::{PrefabInfo, PrefabStore, RepositoryError, SceneRepository};
use mapsloth_domain::scene::Scene;

use crate::FileSceneRepository;

const EXTENSION: &str = "slothprefab";

/// Keeps prefabs in a directory.
#[derive(Debug, Clone)]
pub struct FilePrefabStore {
    dir: PathBuf,
}

impl FilePrefabStore {
    /// Prefabs live in `dir` (created when the first one is saved).
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    fn path(&self, key: &str) -> Result<PathBuf, RepositoryError> {
        // Keys are hex ids; anything else could escape the directory.
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(RepositoryError::Invalid(format!(
                "invalid prefab key {key:?}"
            )));
        }
        Ok(self.dir.join(format!("{key}.{EXTENSION}")))
    }
}

fn io(e: std::io::Error) -> RepositoryError {
    RepositoryError::Io(e.to_string())
}

impl PrefabStore for FilePrefabStore {
    fn save(&self, prefab: &Scene) -> Result<String, RepositoryError> {
        let key = format!("{:032x}", prefab.id.0);
        fs::create_dir_all(&self.dir).map_err(io)?;
        FileSceneRepository.save(prefab, &self.path(&key)?)?;
        Ok(key)
    }

    fn list(&self) -> Result<Vec<PrefabInfo>, RepositoryError> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(io(e)),
        };
        let mut found: Vec<PrefabInfo> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some(EXTENSION))
            .filter_map(|p| {
                let key = p.file_stem()?.to_str()?.to_string();
                // Damaged files are skipped rather than hiding all others.
                let scene = FileSceneRepository.load(&p).ok()?;
                Some(PrefabInfo {
                    key,
                    name: scene.name,
                })
            })
            .collect();
        found.sort_by_key(|a| a.name.to_lowercase());
        Ok(found)
    }

    fn load(&self, key: &str) -> Result<Scene, RepositoryError> {
        FileSceneRepository.load(&self.path(key)?)
    }

    fn remove(&self, key: &str) -> Result<(), RepositoryError> {
        match fs::remove_file(self.path(key)?) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(io(e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use mapsloth_application::{document::new_scene, ports::SequentialIdGenerator};

    use super::*;

    #[test]
    fn prefabs_are_saved_listed_by_name_loaded_and_removed() {
        let dir = tempfile::tempdir().unwrap();
        let store = FilePrefabStore::new(dir.path().join("prefabs"));
        assert!(store.list().unwrap().is_empty(), "no directory yet");
        let mut ids = SequentialIdGenerator::default();
        let mut keys = Vec::new();
        for name in ["torch", "Altar"] {
            let mut prefab = new_scene(&mut ids);
            prefab.name = name.into();
            keys.push(store.save(&prefab).unwrap());
        }
        let names: Vec<String> = store.list().unwrap().into_iter().map(|p| p.name).collect();
        assert_eq!(names, ["Altar", "torch"]);
        assert_eq!(store.load(&keys[0]).unwrap().name, "torch");
        store.remove(&keys[0]).unwrap();
        store.remove(&keys[0]).unwrap();
        assert_eq!(store.list().unwrap().len(), 1);
        assert!(store.load("../x").is_err());
    }
}
