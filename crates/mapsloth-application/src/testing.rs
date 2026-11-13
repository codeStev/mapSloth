//! Test support for the storage ports (feature `test-support`): in-memory
//! fakes and one contract per port that every implementation must pass,
//! fakes included (docs/testing-strategy.md, "Adapter contracts").

use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

use mapsloth_domain::{
    color::Appearance,
    geometry::Point,
    id::SceneId,
    scene::{ContentHash, Scene},
};

use crate::{
    document::{Document, new_scene},
    ports::{
        PrefabInfo, PrefabStore, Recovery, RecoveryStore, RepositoryError, SceneRepository,
        SequentialIdGenerator,
    },
};

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Scenes in memory, by path.
#[derive(Debug, Default)]
pub struct MemorySceneRepository(Mutex<HashMap<PathBuf, Scene>>);

impl SceneRepository for MemorySceneRepository {
    fn load(&self, path: &Path) -> Result<Scene, RepositoryError> {
        locked(&self.0)
            .get(path)
            .cloned()
            .ok_or(RepositoryError::NotFound)
    }

    fn save(&self, scene: &Scene, path: &Path) -> Result<(), RepositoryError> {
        locked(&self.0).insert(path.to_path_buf(), scene.clone());
        Ok(())
    }
}

/// Recovery copies in memory. Counts how often a copy was written.
#[derive(Debug, Default)]
pub struct MemoryRecoveryStore {
    copies: Mutex<BTreeMap<String, (Option<PathBuf>, Scene)>>,
    writes: Mutex<usize>,
}

impl MemoryRecoveryStore {
    /// How many copies were written so far (replacing counts).
    pub fn writes(&self) -> usize {
        *locked(&self.writes)
    }
}

impl RecoveryStore for MemoryRecoveryStore {
    fn store(
        &self,
        key: &str,
        original: Option<&Path>,
        scene: &Scene,
    ) -> Result<(), RepositoryError> {
        *locked(&self.writes) += 1;
        locked(&self.copies).insert(key.into(), (original.map(Path::to_path_buf), scene.clone()));
        Ok(())
    }

    fn list(&self) -> Result<Vec<Recovery>, RepositoryError> {
        Ok(locked(&self.copies)
            .iter()
            .map(|(key, (original, scene))| Recovery {
                key: key.clone(),
                name: scene.name.clone(),
                original: original.clone(),
                saved_at: 0,
            })
            .collect())
    }

    fn load(&self, key: &str) -> Result<Scene, RepositoryError> {
        locked(&self.copies)
            .get(key)
            .map(|(_, scene)| scene.clone())
            .ok_or(RepositoryError::NotFound)
    }

    fn remove(&self, key: &str) -> Result<(), RepositoryError> {
        locked(&self.copies).remove(key);
        Ok(())
    }
}

/// Prefabs in memory. Clones share the prefabs.
#[derive(Debug, Clone, Default)]
pub struct MemoryPrefabStore(Arc<Mutex<BTreeMap<String, Scene>>>);

impl PrefabStore for MemoryPrefabStore {
    fn save(&self, prefab: &Scene) -> Result<String, RepositoryError> {
        let key = format!("{:032x}", prefab.id.0);
        locked(&self.0).insert(key.clone(), prefab.clone());
        Ok(key)
    }

    fn list(&self) -> Result<Vec<PrefabInfo>, RepositoryError> {
        let mut found: Vec<PrefabInfo> = locked(&self.0)
            .iter()
            .map(|(key, prefab)| PrefabInfo {
                key: key.clone(),
                name: prefab.name.clone(),
            })
            .collect();
        found.sort_by_key(|info| info.name.to_lowercase());
        Ok(found)
    }

    fn load(&self, key: &str) -> Result<Scene, RepositoryError> {
        locked(&self.0)
            .get(key)
            .cloned()
            .ok_or(RepositoryError::NotFound)
    }

    fn remove(&self, key: &str) -> Result<(), RepositoryError> {
        locked(&self.0).remove(key);
        Ok(())
    }
}

/// A map named `name` with one object on it, with scene id `id`.
fn sample(id: u128, name: &str) -> Scene {
    let mut ids = SequentialIdGenerator::default();
    let mut document = Document::new(new_scene(&mut ids));
    let asset = ContentHash::parse(&format!("sha256-{}", "c".repeat(64))).expect("a valid hash");
    document
        .place_object(&mut ids, asset, Point::new(3.0, 4.0), Appearance::default())
        .expect("a new map has an object layer");
    let mut scene = document.scene().clone();
    scene.id = SceneId(id);
    scene.name = name.into();
    scene
}

/// The contract of [`SceneRepository`]: what was saved is loaded again,
/// saving replaces, a path nothing was saved at is `NotFound`. `dir` is an
/// existing, empty place for the paths.
///
/// # Panics
/// If `repository` breaks the contract.
pub fn scene_repository_contract(repository: &dyn SceneRepository, dir: &Path) {
    let path = dir.join("contract.slothmap");
    assert_eq!(
        repository.load(&path),
        Err(RepositoryError::NotFound),
        "nothing saved yet"
    );

    let first = sample(1, "First");
    repository.save(&first, &path).expect("saving");
    assert_eq!(repository.load(&path).as_ref(), Ok(&first));

    let second = sample(2, "Second");
    repository.save(&second, &path).expect("saving again");
    assert_eq!(
        repository.load(&path).as_ref(),
        Ok(&second),
        "saving replaces"
    );

    let other = dir.join("other.slothmap");
    repository.save(&first, &other).expect("saving elsewhere");
    assert_eq!(repository.load(&other).as_ref(), Ok(&first));
    assert_eq!(
        repository.load(&path).as_ref(),
        Ok(&second),
        "paths are independent"
    );
}

/// The contract of [`RecoveryStore`]: copies are listed with name and
/// original path, replaced per key, and removing is idempotent.
///
/// # Panics
/// If `store` (which must start empty) breaks the contract.
pub fn recovery_store_contract(store: &dyn RecoveryStore) {
    const KEY: &str = "00000000000000000000000000000001";
    const OTHER: &str = "00000000000000000000000000000002";
    assert_eq!(store.list(), Ok(Vec::new()), "starts empty");
    assert_eq!(store.load(KEY), Err(RepositoryError::NotFound));
    assert_eq!(store.remove(KEY), Ok(()), "removing nothing is fine");

    let first = sample(1, "First");
    let original = Path::new("/maps/first.slothmap");
    store.store(KEY, Some(original), &first).expect("storing");
    let listed = store.list().expect("listing");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].key, KEY);
    assert_eq!(listed[0].name, "First");
    assert_eq!(listed[0].original.as_deref(), Some(original));
    assert_eq!(store.load(KEY).as_ref(), Ok(&first));

    let renamed = sample(1, "Renamed");
    store.store(KEY, None, &renamed).expect("storing again");
    let listed = store.list().expect("listing");
    assert_eq!(listed.len(), 1, "one copy per key");
    assert_eq!(listed[0].name, "Renamed");
    assert_eq!(listed[0].original, None);
    assert_eq!(store.load(KEY).as_ref(), Ok(&renamed));

    store
        .store(OTHER, None, &sample(2, "Other"))
        .expect("storing");
    assert_eq!(store.list().expect("listing").len(), 2);
    assert_eq!(store.remove(KEY), Ok(()));
    let listed = store.list().expect("listing");
    assert_eq!(listed.len(), 1, "only the removed copy is gone");
    assert_eq!(listed[0].key, OTHER);
    assert_eq!(store.load(KEY), Err(RepositoryError::NotFound));
    assert_eq!(store.remove(KEY), Ok(()), "removing twice is fine");
}

/// The contract of [`PrefabStore`]: prefabs are listed by name, replaced
/// per scene id, and removing is idempotent.
///
/// # Panics
/// If `store` (which must start empty) breaks the contract.
pub fn prefab_store_contract(store: &dyn PrefabStore) {
    assert_eq!(store.list(), Ok(Vec::new()), "starts empty");

    let well = sample(1, "well");
    let key = store.save(&well).expect("saving");
    assert_eq!(store.load(&key).as_ref(), Ok(&well));
    let altar = sample(2, "Altar");
    let altar_key = store.save(&altar).expect("saving");
    assert_ne!(key, altar_key, "one key per prefab");
    let names = |store: &dyn PrefabStore| -> Vec<String> {
        let listed = store.list().expect("listing");
        listed.into_iter().map(|info| info.name).collect()
    };
    assert_eq!(names(store), ["Altar", "well"], "by name, ignoring case");

    let renamed = sample(1, "Old well");
    assert_eq!(
        store.save(&renamed).as_ref(),
        Ok(&key),
        "same scene id, same key"
    );
    assert_eq!(names(store), ["Altar", "Old well"], "saving replaces");
    assert_eq!(store.load(&key).as_ref(), Ok(&renamed));

    assert_eq!(store.remove(&key), Ok(()));
    assert_eq!(names(store), ["Altar"]);
    assert_eq!(store.load(&key), Err(RepositoryError::NotFound));
    assert_eq!(store.remove(&key), Ok(()), "removing twice is fine");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_memory_scene_repository_keeps_the_contract() {
        scene_repository_contract(&MemorySceneRepository::default(), Path::new("/maps"));
    }

    #[test]
    fn the_memory_recovery_store_keeps_the_contract() {
        recovery_store_contract(&MemoryRecoveryStore::default());
    }

    #[test]
    fn the_memory_prefab_store_keeps_the_contract() {
        prefab_store_contract(&MemoryPrefabStore::default());
    }
}
