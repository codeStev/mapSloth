//! Scenarios of new, open, save, closing and autosave.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use mapsloth_application::{
    camera::Camera,
    document::{Document, new_scene},
    ports::{
        NoAssets, Recovery, RecoveryStore, RepositoryError, SceneRepository, SequentialIdGenerator,
    },
    selection::Selection,
    snap::SnapSettings,
    testing::{EmptyAssetLibrary, MemoryRecoveryStore, MemorySceneRepository},
};
use mapsloth_domain::{
    color::Appearance,
    geometry::Point,
    scene::{ContentHash, Scene},
};
use mapsloth_plugin_api::{Handled, Tool};

use super::*;

/// A repository the test keeps looking into after the session got it.
struct SharedRepository(Arc<MemorySceneRepository>);

impl SceneRepository for SharedRepository {
    fn load(&self, path: &Path) -> Result<Scene, RepositoryError> {
        self.0.load(path)
    }
    fn save(&self, scene: &Scene, path: &Path) -> Result<(), RepositoryError> {
        self.0.save(scene, path)
    }
}

/// A recovery store the test keeps looking into.
struct SharedRecovery(Arc<MemoryRecoveryStore>);

impl RecoveryStore for SharedRecovery {
    fn store(
        &self,
        key: &str,
        original: Option<&Path>,
        scene: &Scene,
    ) -> Result<(), RepositoryError> {
        self.0.store(key, original, scene)
    }
    fn list(&self) -> Result<Vec<Recovery>, RepositoryError> {
        self.0.list()
    }
    fn load(&self, key: &str) -> Result<Scene, RepositoryError> {
        self.0.load(key)
    }
    fn remove(&self, key: &str) -> Result<(), RepositoryError> {
        self.0.remove(key)
    }
}

pub(crate) struct Fixture {
    pub(crate) session: Session,
    pub(crate) ids: SequentialIdGenerator,
    pub(crate) selection: Selection,
    pub(crate) camera: Option<Camera>,
    repository: Arc<MemorySceneRepository>,
    recovery: Arc<MemoryRecoveryStore>,
}

impl Fixture {
    pub(crate) fn new() -> Self {
        Self::with_tools(Vec::new())
    }

    pub(crate) fn with_tools(tools: Vec<Box<dyn Tool>>) -> Self {
        let mut ids = SequentialIdGenerator::default();
        let (repository, recovery) = (Arc::default(), Arc::default());
        let ports = SessionPorts {
            repository: Arc::new(SharedRepository(Arc::clone(&repository))),
            recovery: Box::new(SharedRecovery(Arc::clone(&recovery))),
            importers: Vec::new(),
            tools,
        };
        let session = Session::new(ports, Document::new(new_scene(&mut ids)));
        Self {
            session,
            ids,
            selection: Selection::default(),
            camera: None,
            repository,
            recovery,
        }
    }

    /// Sends `intent`; returns whether it was used and what came out.
    pub(crate) fn dispatch(&mut self, intent: Intent) -> (Handled, Vec<Event>) {
        let mut cx = Context {
            ids: &mut self.ids,
            library: &EmptyAssetLibrary,
            assets: &NoAssets,
            selection: &mut self.selection,
            camera: &mut self.camera,
            view_size: Point::new(640.0, 480.0),
            snap: SnapSettings::default(),
            picked_asset: None,
            color: None,
        };
        let handled = self.session.dispatch(intent, &mut cx);
        let events = std::iter::from_fn(|| self.session.next_event()).collect();
        (handled, events)
    }

    pub(crate) fn send(&mut self, intent: Intent) -> Vec<Event> {
        self.dispatch(intent).1
    }

    /// An unsaved change: an object placed.
    fn edit(&mut self) {
        let asset = ContentHash::parse(&format!("sha256-{}", "a".repeat(64))).unwrap();
        self.session
            .document_mut()
            .place_object(
                &mut self.ids,
                asset,
                Point::new(1.0, 1.0),
                Appearance::default(),
            )
            .unwrap();
    }

    fn objects(&self) -> usize {
        self.session.document().scene().objects.len()
    }
}

#[test]
fn a_new_map_replaces_an_unchanged_one_without_asking() {
    let mut f = Fixture::new();
    let before = f.session.document().generation();
    assert_eq!(f.send(Intent::NewMap(Point::new(20.0, 10.0))), vec![]);
    assert_ne!(f.session.document().generation(), before);
    assert_eq!(f.session.document().scene().size, Point::new(20.0, 10.0));
    assert_eq!(
        f.session.take_status().as_deref(),
        Some("New map, 20 × 10 cells")
    );
}

#[test]
fn unsaved_changes_are_asked_about_and_cancel_keeps_them() {
    let mut f = Fixture::new();
    f.edit();
    let events = f.send(Intent::NewMap(Point::new(5.0, 5.0)));
    assert_eq!(
        events,
        vec![Event::AskSaveChanges {
            map: "Untitled map".into()
        }]
    );
    let cancelled = f.send(Intent::Answer(Answer::SaveChanges(SaveChoice::Cancel)));
    assert_eq!(cancelled, vec![]);
    assert_eq!(f.objects(), 1, "the map stays as it was");
    assert!(f.session.document().is_dirty());
}

#[test]
fn dropping_changes_removes_their_autosave_copy() {
    let mut f = Fixture::new();
    f.edit();
    f.send(Intent::AutosaveTick);
    assert_eq!(
        f.recovery.list().unwrap().len(),
        1,
        "the change was autosaved"
    );
    f.send(Intent::NewMap(Point::new(5.0, 5.0)));
    f.send(Intent::Answer(Answer::SaveChanges(SaveChoice::Discard)));
    assert_eq!(f.objects(), 0, "a new, empty map");
    assert!(f.recovery.list().unwrap().is_empty(), "the copy is gone");
}

#[test]
fn saving_first_asks_for_a_file_and_adds_the_extension() {
    let mut f = Fixture::new();
    f.edit();
    f.send(Intent::NewMap(Point::new(5.0, 5.0)));
    let asked = f.send(Intent::Answer(Answer::SaveChanges(SaveChoice::Save)));
    let [Event::AskPath(PathRequest::Save { suggested, filter })] = asked.as_slice() else {
        panic!("asks where to save: {asked:?}");
    };
    assert_eq!(suggested, "Untitled map.slothmap");
    assert_eq!(filter.extensions, vec!["slothmap".to_string()]);
    f.send(Intent::Answer(Answer::Path(Some(PathBuf::from(
        "/maps/cave",
    )))));
    let saved = f.repository.load(Path::new("/maps/cave.slothmap")).unwrap();
    assert_eq!(saved.objects.len(), 1, "saved with the change");
    assert_eq!(f.objects(), 0, "then the new map");
}

#[test]
fn cancelling_the_file_keeps_the_map() {
    let mut f = Fixture::new();
    f.edit();
    f.send(Intent::Close);
    f.send(Intent::Answer(Answer::SaveChanges(SaveChoice::Save)));
    f.send(Intent::Answer(Answer::Path(None)));
    assert!(!f.session.take_close_allowed(), "closing stops");
    assert_eq!(f.objects(), 1);
}

#[test]
fn closing_goes_through_without_changes_or_once_they_are_dealt_with() {
    let mut f = Fixture::new();
    f.send(Intent::Close);
    assert!(f.session.take_close_allowed());
    assert!(!f.session.take_close_allowed(), "only once");
    f.edit();
    f.send(Intent::Close);
    assert!(!f.session.take_close_allowed(), "asking first");
    f.send(Intent::Answer(Answer::SaveChanges(SaveChoice::Discard)));
    assert!(f.session.take_close_allowed());
}

#[test]
fn opening_asks_for_the_file_and_reports_a_missing_one() {
    let mut f = Fixture::new();
    let mut ids = SequentialIdGenerator::default();
    let mut other = Document::new(new_scene(&mut ids));
    other
        .save_as(f.repository.as_ref(), Path::new("/maps/hall.slothmap"))
        .unwrap();
    let asked = f.send(Intent::OpenMap);
    let [Event::AskPath(PathRequest::Open { filters })] = asked.as_slice() else {
        panic!("asks for the file: {asked:?}");
    };
    assert_eq!(filters[0].name, "MapSloth map");
    f.send(Intent::Answer(Answer::Path(Some(
        "/maps/hall.slothmap".into(),
    ))));
    assert_eq!(
        f.session.document().path(),
        Some(Path::new("/maps/hall.slothmap"))
    );

    f.send(Intent::OpenMap);
    let failed = f.send(Intent::Answer(Answer::Path(Some(
        "/maps/gone.slothmap".into(),
    ))));
    let [Event::Error { title, .. }] = failed.as_slice() else {
        panic!("reports the failure: {failed:?}");
    };
    assert_eq!(title, "Could not open map");
}

#[test]
fn recovery_copies_are_offered_one_by_one() {
    let mut f = Fixture::new();
    let mut ids = SequentialIdGenerator::default();
    for name in ["Cave", "Tower"] {
        let mut scene = new_scene(&mut ids);
        scene.name = name.into();
        f.recovery.store(name, None, &scene).unwrap();
    }
    let first = f.send(Intent::OfferRecoveries);
    let [Event::AskRestore { map, .. }] = first.as_slice() else {
        panic!("offers a copy: {first:?}");
    };
    assert_eq!(map, "Cave");
    let second = f.send(Intent::Answer(Answer::Restore(false)));
    assert_eq!(
        f.recovery.list().unwrap().len(),
        1,
        "the declined copy is deleted"
    );
    let [Event::AskRestore { map, .. }] = second.as_slice() else {
        panic!("offers the next one: {second:?}");
    };
    assert_eq!(map, "Tower");
    assert_eq!(f.send(Intent::Answer(Answer::Restore(true))), vec![]);
    assert_eq!(f.session.document().scene().name, "Tower");
    assert!(f.session.document().is_dirty(), "unsaved until saved");
    assert_eq!(
        f.session.take_status().as_deref(),
        Some("Restored “Tower” – save to keep it")
    );
}

#[test]
fn an_answer_without_a_question_does_nothing() {
    let mut f = Fixture::new();
    assert_eq!(f.send(Intent::Answer(Answer::Restore(true))), vec![]);
    assert_eq!(
        f.send(Intent::Answer(Answer::Path(Some("/x".into())))),
        vec![]
    );
    assert_eq!(f.objects(), 0);
}
