//! Use case: autosave (ADR-0029). At every tick, a document with unsaved
//! changes that weren't autosaved yet gets a recovery copy; a document
//! without unsaved changes loses its copy. After a crash, the copies are
//! offered for restoring at the next start.

use crate::{
    document::Document,
    ports::{Recovery, RecoveryStore, RepositoryError},
};

/// The recovery key of `document`: its scene id and, once it has a file, a
/// hash of its path (a map saved under another name keeps its scene id, and
/// both may have unsaved changes at once, ADR-0119). Only hex digits.
pub fn key(document: &Document) -> String {
    let id = document.scene().id.0;
    match document.path() {
        Some(path) => format!("{id:032x}{:016x}", fnv1a(&path.to_string_lossy())),
        None => format!("{id:032x}"),
    }
}

/// FNV-1a: the same in every run and version, unlike the standard hasher.
fn fnv1a(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Remembers what was autosaved last, so unchanged documents aren't
/// written again.
#[derive(Debug, Default)]
pub struct Autosave {
    /// (key, document generation, editor revision) of the last copy.
    last: Option<(String, u64, u64)>,
}

impl Autosave {
    /// For a document restored from the copy `key`, which goes once the
    /// document is saved or autosaved under another key.
    pub fn restored(key: impl Into<String>) -> Self {
        Self {
            last: Some((key.into(), 0, u64::MAX)),
        }
    }

    /// Stores or removes `document`'s recovery copy as needed. Returns
    /// `true` if a copy was written.
    pub fn tick(
        &mut self,
        document: &Document,
        store: &dyn RecoveryStore,
    ) -> Result<bool, RepositoryError> {
        let key = key(document);
        if !document.is_dirty() {
            // Saved since: the copy (of whichever document it was) is obsolete.
            if let Some((last, ..)) = self.last.take() {
                store.remove(&last)?;
            }
            return Ok(false);
        }
        let state = (
            key.clone(),
            document.generation(),
            document.editor().revision(),
        );
        if self.last.as_ref() == Some(&state) {
            return Ok(false);
        }
        store.store(&key, document.path(), document.scene())?;
        if let Some((last, ..)) = self.last.replace(state)
            && last != key
        {
            store.remove(&last)?;
        }
        Ok(true)
    }

    /// Drops `document`'s recovery copy (after saving it, or when the user
    /// chose to discard its changes).
    pub fn discard(
        &mut self,
        document: &Document,
        store: &dyn RecoveryStore,
    ) -> Result<(), RepositoryError> {
        if let Some((last, ..)) = self.last.take() {
            store.remove(&last)?;
        }
        store.remove(&key(document))
    }
}

/// Recovery copies left over from an earlier run, newest first.
pub fn pending(store: &dyn RecoveryStore) -> Result<Vec<Recovery>, RepositoryError> {
    store.list()
}

/// Restores copy `recovery` as an unsaved document belonging to its
/// original file.
pub fn restore(
    store: &dyn RecoveryStore,
    recovery: &Recovery,
) -> Result<Document, RepositoryError> {
    let scene = store.load(&recovery.key)?;
    Ok(Document::recovered(scene, recovery.original.clone()))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use mapsloth_domain::{
        color::Appearance,
        geometry::Point,
        scene::{ContentHash, Scene},
    };

    use super::*;
    use crate::{
        document::new_scene,
        ports::{SceneRepository, SequentialIdGenerator, StoredMap},
        testing::MemoryRecoveryStore,
    };

    /// A repository that accepts every save (only the document state matters).
    struct DiscardSceneRepository;

    impl SceneRepository for DiscardSceneRepository {
        fn list(&self, _: &Path) -> Result<Vec<StoredMap>, RepositoryError> {
            Ok(Vec::new())
        }
        fn load(&self, _: &Path) -> Result<Scene, RepositoryError> {
            Err(RepositoryError::NotFound)
        }
        fn save(&self, _: &Scene, _: &Path) -> Result<(), RepositoryError> {
            Ok(())
        }
    }

    fn edit(doc: &mut Document, ids: &mut SequentialIdGenerator) {
        let asset = ContentHash::parse(&format!("sha256-{}", "a".repeat(64))).unwrap();
        doc.place_object(ids, asset, Point::new(1.0, 1.0), Appearance::default())
            .unwrap();
    }

    #[test]
    fn only_unsaved_changes_are_kept_and_only_once() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let (store, mut autosave) = (MemoryRecoveryStore::default(), Autosave::default());
        assert!(!autosave.tick(&doc, &store).unwrap(), "nothing to keep");
        edit(&mut doc, &mut ids);
        assert!(autosave.tick(&doc, &store).unwrap());
        assert!(!autosave.tick(&doc, &store).unwrap(), "unchanged since");
        assert_eq!(store.writes(), 1);
        edit(&mut doc, &mut ids);
        assert!(autosave.tick(&doc, &store).unwrap());

        doc.save_as(&DiscardSceneRepository, Path::new("/maps/a.slothmap"))
            .unwrap();
        autosave.tick(&doc, &store).unwrap();
        assert!(pending(&store).unwrap().is_empty(), "saved: no copy needed");
    }

    #[test]
    fn restored_documents_are_unsaved_and_keep_their_file() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let store = MemoryRecoveryStore::default();
        edit(&mut doc, &mut ids);
        store
            .store(
                &key(&doc),
                Some(Path::new("/maps/crypt.slothmap")),
                doc.scene(),
            )
            .unwrap();
        let found = pending(&store).unwrap();
        assert_eq!(found.len(), 1);
        let restored = restore(&store, &found[0]).unwrap();
        assert_eq!(restored.scene(), doc.scene());
        assert!(restored.is_dirty());
        assert_eq!(restored.path(), Some(Path::new("/maps/crypt.slothmap")));
        // The copy was kept under another key: it goes too.
        assert_ne!(key(&restored), found[0].key);
        let mut autosave = Autosave::restored(&found[0].key);
        assert!(autosave.tick(&restored, &store).unwrap());
        let left = pending(&store).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].key, key(&restored));
        autosave.discard(&restored, &store).unwrap();
        assert!(pending(&store).unwrap().is_empty());
    }

    #[test]
    fn copies_of_a_map_under_two_names_have_a_recovery_copy_each() {
        let mut ids = SequentialIdGenerator::default();
        let scene = new_scene(&mut ids);
        let named = |path: &str| Document::recovered(scene.clone(), Some(path.into()));
        let (a, b) = (named("/maps/a.slothmap"), named("/maps/b.slothmap"));
        assert_ne!(key(&a), key(&b));
        assert_eq!(key(&a), key(&named("/maps/a.slothmap")));
        assert!(key(&a).bytes().all(|c| c.is_ascii_hexdigit()));
    }
}
