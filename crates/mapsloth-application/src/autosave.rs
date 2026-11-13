//! Use case: autosave (ADR-0029). At every tick, a document with unsaved
//! changes that weren't autosaved yet gets a recovery copy; a document
//! without unsaved changes loses its copy. After a crash, the copies are
//! offered for restoring at the next start.

use crate::{
    document::Document,
    ports::{Recovery, RecoveryStore, RepositoryError},
};

/// The recovery key of `document`: its scene id, stable across saves.
pub fn key(document: &Document) -> String {
    format!("{:032x}", document.scene().id.0)
}

/// Remembers what was autosaved last, so unchanged documents aren't
/// written again.
#[derive(Debug, Default)]
pub struct Autosave {
    /// (key, document generation, editor revision) of the last copy.
    last: Option<(String, u64, u64)>,
}

impl Autosave {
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
        self.last = Some(state);
        Ok(true)
    }

    /// Drops `document`'s recovery copy (after saving it, or when the user
    /// chose to discard its changes).
    pub fn discard(
        &mut self,
        document: &Document,
        store: &dyn RecoveryStore,
    ) -> Result<(), RepositoryError> {
        self.last = None;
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
    use std::{
        cell::RefCell,
        collections::BTreeMap,
        path::{Path, PathBuf},
    };

    use mapsloth_domain::{
        color::Appearance,
        geometry::Point,
        scene::{ContentHash, Scene},
    };

    use super::*;
    use crate::{
        document::new_scene,
        ports::{SceneRepository, SequentialIdGenerator},
    };

    /// In-memory recovery store (a fake of the driven port).
    #[derive(Default)]
    struct Memory {
        copies: RefCell<BTreeMap<String, (Option<PathBuf>, Scene)>>,
        writes: RefCell<usize>,
    }

    impl RecoveryStore for Memory {
        fn store(
            &self,
            key: &str,
            original: Option<&Path>,
            scene: &Scene,
        ) -> Result<(), RepositoryError> {
            *self.writes.borrow_mut() += 1;
            self.copies
                .borrow_mut()
                .insert(key.into(), (original.map(Path::to_path_buf), scene.clone()));
            Ok(())
        }
        fn list(&self) -> Result<Vec<Recovery>, RepositoryError> {
            Ok(self
                .copies
                .borrow()
                .iter()
                .map(|(k, (o, s))| Recovery {
                    key: k.clone(),
                    name: s.name.clone(),
                    original: o.clone(),
                    saved_at: 0,
                })
                .collect())
        }
        fn load(&self, key: &str) -> Result<Scene, RepositoryError> {
            self.copies
                .borrow()
                .get(key)
                .map(|(_, s)| s.clone())
                .ok_or(RepositoryError::NotFound)
        }
        fn remove(&self, key: &str) -> Result<(), RepositoryError> {
            self.copies.borrow_mut().remove(key);
            Ok(())
        }
    }

    /// A repository that accepts every save (only the document state matters).
    struct DiscardSceneRepository;

    impl SceneRepository for DiscardSceneRepository {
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
        let (store, mut autosave) = (Memory::default(), Autosave::default());
        assert!(!autosave.tick(&doc, &store).unwrap(), "nothing to keep");
        edit(&mut doc, &mut ids);
        assert!(autosave.tick(&doc, &store).unwrap());
        assert!(!autosave.tick(&doc, &store).unwrap(), "unchanged since");
        assert_eq!(*store.writes.borrow(), 1);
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
        let (store, mut autosave) = (Memory::default(), Autosave::default());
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
        autosave.discard(&restored, &store).unwrap();
        assert!(pending(&store).unwrap().is_empty());
    }
}
