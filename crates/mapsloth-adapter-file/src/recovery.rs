//! Recovery copies for autosave (ADR-0029): `<key>.slothmap` plus
//! `<key>.json` with the map's name and original path, in one directory.

use std::{
    fs,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use mapsloth_application::ports::{Recovery, RecoveryStore, RepositoryError, SceneRepository};
use mapsloth_domain::scene::Scene;
use serde_json::{Value, json};

use crate::{FileSceneRepository, write_atomically};

/// Keeps recovery copies in a directory.
#[derive(Debug, Clone)]
pub struct FileRecoveryStore {
    dir: PathBuf,
}

impl FileRecoveryStore {
    /// Copies live in `dir` (created when the first one is stored).
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    fn paths(&self, key: &str) -> Result<(PathBuf, PathBuf), RepositoryError> {
        // Keys are hex ids; anything else could escape the directory.
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(RepositoryError::Invalid(format!(
                "invalid recovery key {key:?}"
            )));
        }
        Ok((
            self.dir.join(format!("{key}.slothmap")),
            self.dir.join(format!("{key}.json")),
        ))
    }
}

fn io(e: std::io::Error) -> RepositoryError {
    RepositoryError::Io(e.to_string())
}

impl RecoveryStore for FileRecoveryStore {
    fn store(
        &self,
        key: &str,
        original: Option<&Path>,
        scene: &Scene,
    ) -> Result<(), RepositoryError> {
        let (map, meta) = self.paths(key)?;
        fs::create_dir_all(&self.dir).map_err(io)?;
        FileSceneRepository.save(scene, &map)?;
        let info = json!({
            "name": scene.name,
            "original": original.map(|p| p.to_string_lossy().into_owned()),
        });
        write_atomically(&meta, &info.to_string()).map_err(io)
    }

    fn list(&self) -> Result<Vec<Recovery>, RepositoryError> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(io(e)),
        };
        let mut found = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Some(key) = path
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::to_string)
            else {
                continue;
            };
            let Ok((map, _)) = self.paths(&key) else {
                continue;
            };
            let Ok(modified) = fs::metadata(&map).and_then(|m| m.modified()) else {
                continue;
            };
            let info: Value = fs::read_to_string(&path)
                .ok()
                .and_then(|t| serde_json::from_str(&t).ok())
                .unwrap_or(Value::Null);
            found.push(Recovery {
                name: info["name"].as_str().unwrap_or("Untitled map").to_string(),
                original: info["original"].as_str().map(PathBuf::from),
                saved_at: modified
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs()),
                key,
            });
        }
        found.sort_by_key(|r| std::cmp::Reverse(r.saved_at));
        Ok(found)
    }

    fn load(&self, key: &str) -> Result<Scene, RepositoryError> {
        let (map, _) = self.paths(key)?;
        FileSceneRepository.load(&map)
    }

    fn remove(&self, key: &str) -> Result<(), RepositoryError> {
        let (map, meta) = self.paths(key)?;
        for path in [map, meta] {
            match fs::remove_file(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(io(e)),
            }
        }
        Ok(())
    }
}
