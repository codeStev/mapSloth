//! Test support for the storage ports (feature `test-support`): in-memory
//! fakes and one contract per port that every implementation must pass,
//! fakes included (docs/testing-strategy.md, "Adapter contracts").

use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

use mapsloth_domain::{
    collection::Collection,
    color::Appearance,
    geometry::Point,
    id::SceneId,
    scene::{ContentHash, Scene},
};

use crate::{
    document::{Document, new_scene},
    ports::{
        AssetError, AssetFacets, AssetLibrary, AssetLocation, AssetQuery, AssetSummary,
        CollectionStore, ImportReport, PackInfo, PrefabInfo, PrefabStore, Recovery, RecoveryStore,
        RepositoryError, SceneRepository, SequentialIdGenerator, StoredMap,
    },
    progress::Progress,
};

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Scenes in memory, by path.
#[derive(Debug, Default)]
pub struct MemorySceneRepository(Mutex<HashMap<PathBuf, Scene>>);

impl SceneRepository for MemorySceneRepository {
    /// The maps whose path is in `dir`, all written at time 0.
    fn list(&self, dir: &Path) -> Result<Vec<StoredMap>, RepositoryError> {
        let mut maps: Vec<StoredMap> = locked(&self.0)
            .keys()
            .filter(|p| p.parent() == Some(dir))
            .map(|path| StoredMap {
                path: path.clone(),
                modified: 0,
            })
            .collect();
        maps.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(maps)
    }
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

/// Collections in memory, by path; the maps there are the repository's.
#[derive(Debug, Default)]
pub struct MemoryCollectionStore {
    collections: Mutex<HashMap<PathBuf, Collection>>,
    packed: Mutex<HashMap<PathBuf, Collection>>,
    maps: Arc<MemorySceneRepository>,
}

impl MemoryCollectionStore {
    /// No collections; maps exist if they are in `maps`.
    pub fn with_maps(maps: Arc<MemorySceneRepository>) -> Self {
        Self {
            collections: Mutex::default(),
            packed: Mutex::default(),
            maps,
        }
    }
}

impl CollectionStore for MemoryCollectionStore {
    fn load(&self, path: &Path) -> Result<Collection, RepositoryError> {
        locked(&self.collections)
            .get(path)
            .cloned()
            .ok_or(RepositoryError::NotFound)
    }

    fn save(&self, collection: &Collection, path: &Path) -> Result<(), RepositoryError> {
        locked(&self.collections).insert(path.to_path_buf(), collection.clone());
        Ok(())
    }

    fn pack(&self, collection: &Collection, _: &Path, to: &Path) -> Result<usize, RepositoryError> {
        let mut packed = collection.clone();
        packed.retain_maps(|m| self.exists(&m.file));
        let left_out = collection.maps().len() - packed.maps().len();
        locked(&self.packed).insert(to.to_path_buf(), packed);
        Ok(left_out)
    }

    fn unpack(&self, path: &Path) -> Result<Option<PathBuf>, RepositoryError> {
        let Some(collection) = locked(&self.packed).get(path).cloned() else {
            return Ok(None);
        };
        let to = path
            .with_extension("")
            .join(path.file_name().unwrap_or_default());
        self.save(&collection, &to)?;
        Ok(Some(to))
    }

    fn exists(&self, path: &Path) -> bool {
        locked(&self.collections).contains_key(path) || self.maps.load(path).is_ok()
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

/// An asset library with no packs: searches find nothing, reads fail.
#[derive(Debug, Clone, Copy, Default)]
pub struct EmptyAssetLibrary;

impl AssetLibrary for EmptyAssetLibrary {
    fn import(&mut self, _: &Path, _: &mut Progress<'_>) -> Result<ImportReport, AssetError> {
        Err(AssetError::Io("the empty library imports nothing".into()))
    }
    fn packs(&self) -> Result<Vec<PackInfo>, AssetError> {
        Ok(Vec::new())
    }
    fn denies_third_party(&self, _: &Path) -> Result<Option<String>, AssetError> {
        Ok(None)
    }
    fn search(&self, _: &AssetQuery) -> Result<Vec<AssetSummary>, AssetError> {
        Ok(Vec::new())
    }
    fn count(&self, _: &AssetQuery) -> Result<usize, AssetError> {
        Ok(0)
    }
    fn facets(&self, _: &AssetQuery) -> Result<AssetFacets, AssetError> {
        Ok(AssetFacets::default())
    }
    fn asset(&self, _: &ContentHash) -> Result<Option<AssetSummary>, AssetError> {
        Ok(None)
    }
    fn find(&self, _: &str, _: &str) -> Result<Option<ContentHash>, AssetError> {
        Ok(None)
    }
    fn read(&self, _: &ContentHash) -> Result<Vec<u8>, AssetError> {
        Err(AssetError::Io("the empty library has no assets".into()))
    }
    fn locations(&self, _: &ContentHash) -> Result<Vec<AssetLocation>, AssetError> {
        Ok(Vec::new())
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

/// Environment variable that makes [`assert_golden`] write the golden
/// file instead of comparing against it (after a deliberate change:
/// `MAPSLOTH_BLESS=1 cargo test`, then review the diff in git).
pub const BLESS: &str = "MAPSLOTH_BLESS";

/// Compares `actual` with the golden file at `path` (relative paths are
/// taken from the crate under test). With [`BLESS`] set, writes it.
///
/// # Panics
/// If the file is missing or differs, naming the first differing line.
pub fn assert_golden(path: &Path, actual: &str) {
    let path = if path.is_relative() {
        Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default()).join(path)
    } else {
        path.to_path_buf()
    };
    if std::env::var_os(BLESS).is_some() {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).expect("creating the golden file's folder");
        }
        std::fs::write(&path, actual).expect("writing the golden file");
        return;
    }
    let expected = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "golden file {}: {e}; run with {BLESS}=1 to create it",
            path.display()
        )
    });
    if expected == actual {
        return;
    }
    let line = expected
        .lines()
        .zip(actual.lines())
        .position(|(a, b)| a != b)
        .unwrap_or_else(|| expected.lines().count().min(actual.lines().count()));
    panic!(
        "{} differs from the output at line {}:\n  golden: {:?}\n  output: {:?}\n\
         If the change is intended, run with {BLESS}=1 and review the diff.",
        path.display(),
        line + 1,
        expected.lines().nth(line).unwrap_or("<end>"),
        actual.lines().nth(line).unwrap_or("<end>"),
    );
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

/// The contract of [`AssetLibrary`] on a folder of images (the source
/// every implementation must accept): importing indexes the images and is
/// idempotent; search, count and paging agree; assets are found by pack
/// path (with another image extension too), by hash, and read back
/// byte for byte. `dir` is an existing, empty place for the folder;
/// `png(width, height, shade)` encodes a distinct PNG.
///
/// # Panics
/// If `library` (which must start empty) breaks the contract.
pub fn asset_library_contract(
    library: &mut dyn AssetLibrary,
    dir: &Path,
    png: &dyn Fn(u32, u32, u8) -> Vec<u8>,
) {
    let all = |text: &str| AssetQuery {
        text: text.into(),
        limit: 100,
        ..AssetQuery::default()
    };
    let names =
        |found: Vec<AssetSummary>| -> Vec<String> { found.into_iter().map(|a| a.name).collect() };
    assert_eq!(library.packs(), Ok(Vec::new()), "starts empty");
    assert_eq!(library.count(&all("")), Ok(0));

    let folder = dir.join("Forest_Kit");
    std::fs::create_dir_all(folder.join("Trees")).expect("creating the folder");
    let big_oak = png(32, 16, 1);
    for (path, bytes) in [
        ("Trees/Big_Oak.png", big_oak.clone()),
        ("Trees/Small_Oak.png", png(8, 8, 2)),
        ("Rock.png", png(16, 16, 3)),
        ("notes.txt", b"not an image".to_vec()),
    ] {
        std::fs::write(folder.join(path), bytes).expect("writing the folder");
    }

    let report = library
        .import(&folder, &mut crate::progress::unwatched)
        .expect("importing a folder of images");
    assert_eq!(report.new_assets, 3, "every image, nothing else");
    assert!(!report.already_imported);
    let pack = report.pack.id.clone();
    let packs = library.packs().expect("listing packs");
    assert_eq!(packs.len(), 1);
    assert_eq!((packs[0].id.as_str(), packs[0].assets), (pack.as_str(), 3));

    let everything = library.search(&all("")).expect("searching");
    assert_eq!(
        names(everything),
        ["Big Oak", "Rock", "Small Oak"],
        "without words: by name"
    );
    assert_eq!(library.count(&all("")), Ok(3));
    let page = AssetQuery {
        offset: 1,
        limit: 1,
        ..all("")
    };
    assert_eq!(names(library.search(&page).expect("paging")), ["Rock"]);
    assert_eq!(library.count(&page), Ok(3), "counting ignores paging");
    let oaks = library.search(&all("OAK")).expect("searching");
    assert_eq!(oaks.len(), 2, "words match case-insensitively");
    assert!(oaks.iter().all(|a| a.name.ends_with("Oak")));
    assert_eq!(library.count(&all("oak")), Ok(2));
    assert_eq!(
        library.count(&all("oak rock")),
        Ok(0),
        "all words must match"
    );
    let facets = library.facets(&all("")).expect("facets");
    let in_categories: usize = facets.categories.iter().map(|c| c.count).sum();
    assert_eq!(in_categories, 3, "every asset is in one category");

    let hash = library
        .find(&pack, "Trees/Big_Oak.png")
        .expect("finding")
        .expect("found by its pack path");
    assert_eq!(
        library.find(&pack, "Trees/Big_Oak.webp"),
        Ok(Some(hash.clone())),
        "another image extension is accepted"
    );
    assert_eq!(library.find(&pack, "Trees/Pine.png"), Ok(None));
    let asset = library
        .asset(&hash)
        .expect("looking up")
        .expect("known by hash");
    assert_eq!(
        (
            asset.name.as_str(),
            asset.pack.as_str(),
            asset.width,
            asset.height
        ),
        ("Big Oak", pack.as_str(), 32, 16)
    );
    assert_eq!(library.read(&hash), Ok(big_oak), "read back byte for byte");
    let locations = library.locations(&hash).expect("locating");
    assert_eq!(locations.len(), 1);
    let on_disk = std::fs::canonicalize(folder.join("Trees/Big_Oak.png")).expect("the image");
    assert_eq!(
        (
            locations[0].pack.as_str(),
            locations[0].file.as_path(),
            locations[0].inside.as_deref()
        ),
        (pack.as_str(), on_disk.as_path(), None),
        "a folder's image is its own file"
    );
    let unknown = ContentHash::parse(&format!("sha256-{}", "d".repeat(64))).expect("a valid hash");
    assert_eq!(library.asset(&unknown), Ok(None));
    assert_eq!(library.locations(&unknown), Ok(Vec::new()));
    assert!(matches!(
        library.read(&unknown),
        Err(AssetError::UnknownAsset(_))
    ));

    let again = library
        .import(&folder, &mut crate::progress::unwatched)
        .expect("importing again");
    assert_eq!(again.new_assets, 0, "importing again adds nothing");
    assert_eq!(library.count(&all("")), Ok(3));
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
