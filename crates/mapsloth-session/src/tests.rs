//! Scenarios of new, open, save, closing and autosave.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

use mapsloth_application::{
    bake::{LevelBake, SeparateArt},
    document::{Document, new_scene},
    ports::{
        AssetError, AssetFacets, AssetImages, AssetLibrary, AssetLocation, AssetQuery,
        AssetSummary, CollectionStore, DecodedImage, IdGenerator, ImportReport, NoAssets, PackInfo,
        Recovery, RecoveryStore, RepositoryError, SceneRepository, SequentialIdGenerator,
        StoredMap,
    },
    print::{bake::PageImages, model::Page},
    progress::{Progress, Steps},
    secrets::MemorySecretStore,
    snap::SnapSettings,
    testing::{
        EmptyAssetLibrary, MemoryCollectionStore, MemoryPrefabStore, MemoryRecoveryStore,
        MemorySceneRepository,
    },
};
use mapsloth_domain::door::DoorSound;
use mapsloth_domain::{
    collection::Collection,
    color::Appearance,
    geometry::Point,
    scene::{ContentHash, Scene},
};
use mapsloth_plugin_api::{
    Connection, Destination, DoorSoundFiles, ExportError, Exporter, Handled, ImportError, Imported,
    Importer, LinkError, PrintWriter, SceneState, Sent, Service, Tool, VttFolder, VttLink,
    VttStructure, World,
};

use super::*;
use crate::mods_tests::NoteModRuntime;
use crate::pack_tests::NotePackBuilder;
use crate::package_tests::NoteMapPackager;

/// Whether writing fails (a full disk).
type Broken = Arc<AtomicBool>;

fn check(broken: &Broken) -> Result<(), RepositoryError> {
    if broken.load(Ordering::Relaxed) {
        Err(RepositoryError::Io("disk full".into()))
    } else {
        Ok(())
    }
}

/// A repository the test keeps looking into after the session got it.
struct SharedRepository(Arc<MemorySceneRepository>, Broken);

impl SceneRepository for SharedRepository {
    fn list(&self, dir: &Path) -> Result<Vec<StoredMap>, RepositoryError> {
        self.0.list(dir)
    }
    fn load(&self, path: &Path) -> Result<Scene, RepositoryError> {
        self.0.load(path)
    }
    fn save(&self, scene: &Scene, path: &Path) -> Result<(), RepositoryError> {
        check(&self.1)?;
        self.0.save(scene, path)
    }
}

/// A collection store the test keeps looking into.
pub(crate) struct SharedCollections(MemoryCollectionStore, Broken);

impl CollectionStore for SharedCollections {
    fn load(&self, path: &Path) -> Result<Collection, RepositoryError> {
        self.0.load(path)
    }
    fn save(&self, collection: &Collection, path: &Path) -> Result<(), RepositoryError> {
        check(&self.1)?;
        self.0.save(collection, path)
    }
    fn pack(
        &self,
        collection: &Collection,
        path: &Path,
        to: &Path,
    ) -> Result<usize, RepositoryError> {
        check(&self.1)?;
        self.0.pack(collection, path, to)
    }
    fn unpack(&self, path: &Path) -> Result<Option<PathBuf>, RepositoryError> {
        self.0.unpack(path)
    }
    fn exists(&self, path: &Path) -> bool {
        self.0.exists(path)
    }
}

/// A recovery store the test keeps looking into.
struct SharedRecovery(Arc<MemoryRecoveryStore>, Broken);

impl RecoveryStore for SharedRecovery {
    fn store(
        &self,
        key: &str,
        original: Option<&Path>,
        scene: &Scene,
    ) -> Result<(), RepositoryError> {
        check(&self.1)?;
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

/// Every asset is a grey square.
pub(crate) struct Grey;

impl AssetImages for Grey {
    fn decode(&self, _: &ContentHash, _: u32) -> Result<DecodedImage, AssetError> {
        Ok(DecodedImage {
            width: 4,
            height: 4,
            rgba: vec![128; 64],
        })
    }
}

/// Writes one file per export (`<path>`), with the map copy beside it
/// (`<stem>.slothmap`), and notes each export.
#[derive(Default)]
pub(crate) struct NoteExporter {
    pub(crate) written: Mutex<Vec<PathBuf>>,
}

impl Exporter for NoteExporter {
    fn name(&self) -> &str {
        "Note"
    }
    fn extension(&self) -> &str {
        "note"
    }
    fn export(&self, _: &Scene, levels: &[LevelBake], path: &Path) -> Result<(), ExportError> {
        std::fs::write(path, format!("{} levels", levels.len()))
            .map_err(|e| ExportError::Io(e.to_string()))?;
        self.written.lock().unwrap().push(path.to_path_buf());
        Ok(())
    }
    fn map_copy(&self, path: &Path) -> Option<PathBuf> {
        Some(path.with_extension("slothmap"))
    }
}

/// Writes the number of pages to the file (failing for paths with
/// `broken` in them), with progress per page.
struct PagePrinter;

impl PrintWriter for PagePrinter {
    fn name(&self) -> &str {
        "PDF"
    }
    fn extension(&self) -> &str {
        "pdf"
    }
    fn write(
        &self,
        pages: &[Page],
        _: &dyn PageImages,
        path: &Path,
        progress: &mut Progress<'_>,
    ) -> Result<(), ExportError> {
        if path.to_string_lossy().contains("broken") {
            return Err(ExportError::Io("the printer jammed".into()));
        }
        for i in 0..pages.len() {
            progress(i + 1, pages.len())?;
        }
        std::fs::write(path, pages.len().to_string()).map_err(|e| ExportError::Io(e.to_string()))
    }
}

/// A VTT with one open world, "Dev", and a folder "Maps"; the scene it
/// finds is `state`; it notes every scene sent. `closed`: nobody has the
/// world open.
pub(crate) struct FakeLink {
    pub(crate) state: Mutex<SceneState>,
    pub(crate) sent: Mutex<Vec<String>>,
    pub(crate) closed: Mutex<bool>,
    exporter: NoteExporter,
}

impl Default for FakeLink {
    fn default() -> Self {
        Self {
            state: Mutex::new(SceneState::Missing),
            sent: Mutex::default(),
            closed: Mutex::default(),
            exporter: NoteExporter::default(),
        }
    }
}

/// The fake VTT's world.
pub(crate) fn dev_world() -> World {
    World {
        id: "fvtt_1".into(),
        world: "dev".into(),
        title: "Dev".into(),
        version: "14".into(),
        system: "dnd5e".into(),
        online: true,
    }
}

impl VttLink for FakeLink {
    fn id(&self) -> &str {
        "foundry"
    }
    fn name(&self) -> &str {
        "Foundry VTT"
    }
    fn exporter(&self) -> &dyn Exporter {
        &self.exporter
    }
    fn worlds(&self, connection: &Connection) -> Result<Vec<World>, LinkError> {
        if connection.key != "secret" {
            return Err(LinkError::Remote("the relay refused the key".into()));
        }
        Ok(vec![World {
            online: !*self.closed.lock().unwrap(),
            ..dev_world()
        }])
    }
    fn scene_id(&self, scene: &Scene) -> String {
        format!("{:016x}", scene.id.0)
    }
    fn scene_state(&self, _: &Connection, _: &World, _: &str) -> Result<SceneState, LinkError> {
        Ok(*self.state.lock().unwrap())
    }
    fn structure(&self, _: &Connection, _: &World) -> Result<VttStructure, LinkError> {
        Ok(VttStructure {
            folders: vec![VttFolder {
                path: vec!["Maps".into()],
                id: "f1".into(),
            }],
            scenes: Vec::new(),
        })
    }
    fn create_folder(
        &self,
        _: &Connection,
        _: &World,
        name: &str,
        parent: Option<&VttFolder>,
    ) -> Result<VttFolder, LinkError> {
        let mut path = parent.map(|p| p.path.clone()).unwrap_or_default();
        path.push(name.to_string());
        Ok(VttFolder {
            path,
            id: format!("new-{name}"),
        })
    }
    fn door_sound(
        &self,
        _: &Connection,
        _: &str,
        _: DoorSound,
    ) -> Result<DoorSoundFiles, LinkError> {
        Ok(DoorSoundFiles {
            open: Vec::new(),
            close: Vec::new(),
        })
    }
    fn send(
        &self,
        _: &Connection,
        to: &Destination<'_>,
        _: &Scene,
        _: &[LevelBake],
        _: &SeparateArt,
        progress: &mut Steps<'_>,
    ) -> Result<Sent, LinkError> {
        progress("Uploading 1 image…", Some(0.5))?;
        self.sent.lock().unwrap().push(to.scene.to_string());
        Ok(Sent {
            created: *self.state.lock().unwrap() == SceneState::Missing,
            images: 1,
            unchanged: 0,
            removed: 0,
        })
    }
}

/// An empty library that imports packs: two new assets each, except from
/// files named `broken…`; packs named `nope…` ask not to be read.
pub(crate) struct PackLibrary;

impl AssetLibrary for PackLibrary {
    fn import(
        &mut self,
        source: &Path,
        progress: &mut Progress<'_>,
    ) -> Result<ImportReport, AssetError> {
        let name = source.file_name().unwrap().to_string_lossy().to_string();
        if name.starts_with("broken") {
            return Err(AssetError::Io("not a pack".into()));
        }
        progress(1, 2)?;
        progress(2, 2)?;
        Ok(ImportReport {
            pack: PackInfo {
                id: name.clone(),
                name,
                version: "1".into(),
                author: String::new(),
                assets: 2,
                source: source.to_path_buf(),
            },
            new_assets: 2,
            already_imported: false,
        })
    }
    fn packs(&self) -> Result<Vec<PackInfo>, AssetError> {
        Ok(Vec::new())
    }
    fn denies_third_party(&self, source: &Path) -> Result<Option<String>, AssetError> {
        let name = source.file_name().unwrap().to_string_lossy().to_string();
        Ok(name
            .starts_with("nope")
            .then(|| format!("{name} by Someone")))
    }
    /// One crate for searches with "crate".
    fn search(&self, query: &AssetQuery) -> Result<Vec<AssetSummary>, AssetError> {
        if !query.text.contains("crate") {
            return Ok(Vec::new());
        }
        Ok(vec![AssetSummary {
            hash: ContentHash::parse(&format!("sha256-{}", "c".repeat(64))).unwrap(),
            name: "Crate".into(),
            category: "objects".into(),
            pack: "Props".into(),
            width: 256,
            height: 256,
            colorable: false,
            wall_mounted: false,
            tintable: false,
        }])
    }
    fn count(&self, query: &AssetQuery) -> Result<usize, AssetError> {
        EmptyAssetLibrary.count(query)
    }
    fn facets(&self, query: &AssetQuery) -> Result<AssetFacets, AssetError> {
        EmptyAssetLibrary.facets(query)
    }
    /// The crate, by its hash.
    fn asset(&self, hash: &ContentHash) -> Result<Option<AssetSummary>, AssetError> {
        let query = AssetQuery {
            text: "crate".into(),
            ..AssetQuery::default()
        };
        Ok(self.search(&query)?.into_iter().find(|a| &a.hash == hash))
    }
    fn find(&self, pack: &str, path: &str) -> Result<Option<ContentHash>, AssetError> {
        EmptyAssetLibrary.find(pack, path)
    }
    fn read(&self, hash: &ContentHash) -> Result<Vec<u8>, AssetError> {
        EmptyAssetLibrary.read(hash)
    }
    fn locations(&self, hash: &ContentHash) -> Result<Vec<AssetLocation>, AssetError> {
        EmptyAssetLibrary.locations(hash)
    }
}

/// Reads another tool's maps (`.other`): an empty map named after the
/// file, with a note on what was left out.
struct OtherImporter;

impl Importer for OtherImporter {
    fn name(&self) -> &str {
        "Other map"
    }
    fn extension(&self) -> &str {
        "other"
    }
    fn import(
        &self,
        path: &Path,
        ids: &mut dyn IdGenerator,
        _: &dyn AssetLibrary,
    ) -> Result<Imported, ImportError> {
        let mut scene = new_scene(ids);
        scene.name = path.file_stem().unwrap().to_string_lossy().into();
        Ok(Imported {
            scene,
            warnings: vec!["2 trees left out".into()],
        })
    }
}

pub(crate) struct Fixture {
    pub(crate) session: Session,
    pub(crate) ids: SequentialIdGenerator,
    pub(crate) repository: Arc<MemorySceneRepository>,
    pub(crate) recovery: Arc<MemoryRecoveryStore>,
    /// The map collections.
    pub(crate) collections: Arc<SharedCollections>,
    /// The packs built.
    pub(crate) packs: Arc<NotePackBuilder>,
    /// The installed mods.
    pub(crate) mods: Arc<NoteModRuntime>,
    broken: Broken,
    /// The saved stamps, shared with the session.
    pub(crate) prefabs: MemoryPrefabStore,
    /// The export format the session offers.
    pub(crate) exporter: Arc<NoteExporter>,
    /// How often the session signalled news.
    pub(crate) changed: Arc<AtomicUsize>,
    /// The VTT maps are sent to.
    pub(crate) link: Arc<FakeLink>,
    /// The connections' API keys.
    pub(crate) secrets: Arc<MemorySecretStore>,
}

impl Fixture {
    pub(crate) fn new() -> Self {
        Self::with_tools(Vec::new())
    }

    pub(crate) fn with_tools(tools: Vec<Box<dyn Tool>>) -> Self {
        Self::with_parts(tools, Vec::new())
    }

    /// With these service plugins.
    pub(crate) fn with_services(services: Vec<Box<dyn Service>>) -> Self {
        Self::with_parts(Vec::new(), services)
    }

    fn with_parts(tools: Vec<Box<dyn Tool>>, services: Vec<Box<dyn Service>>) -> Self {
        let mut ids = SequentialIdGenerator::default();
        let repository = Arc::<MemorySceneRepository>::default();
        let recovery = Arc::<MemoryRecoveryStore>::default();
        let broken = Broken::default();
        let collections = Arc::new(SharedCollections(
            MemoryCollectionStore::with_maps(Arc::clone(&repository)),
            Arc::clone(&broken),
        ));
        let packs = Arc::<NotePackBuilder>::default();
        let prefabs = MemoryPrefabStore::default();
        let mods = Arc::<NoteModRuntime>::default();
        let exporter = Arc::new(NoteExporter::default());
        let link = Arc::new(FakeLink::default());
        let secrets = Arc::new(MemorySecretStore::default());
        let changed = Arc::new(AtomicUsize::new(0));
        let signal = Arc::clone(&changed);
        let ports = SessionPorts {
            repository: Arc::new(SharedRepository(
                Arc::clone(&repository),
                Arc::clone(&broken),
            )),
            recovery: Box::new(SharedRecovery(Arc::clone(&recovery), Arc::clone(&broken))),
            collections: collections.clone(),
            packs: packs.clone(),
            mods: mods.clone(),
            importers: vec![Arc::new(OtherImporter)],
            tools,
            prefabs: Box::new(prefabs.clone()),
            exporters: vec![exporter.clone() as Arc<dyn Exporter>],
            open_library: Arc::new(|| Ok(Box::new(PackLibrary) as Box<dyn AssetLibrary + Send>)),
            images: Arc::new(Grey),
            printer: Arc::new(PagePrinter),
            packager: Arc::new(NoteMapPackager::default()),
            links: vec![link.clone() as Arc<dyn VttLink>],
            secrets: secrets.clone(),
            services,
            changed: Arc::new(move || {
                signal.fetch_add(1, Ordering::SeqCst);
            }),
        };
        let session = Session::new(ports, Document::new(new_scene(&mut ids)));
        Self {
            session,
            ids,
            repository,
            recovery,
            collections,
            packs,
            mods,
            broken,
            prefabs,
            exporter,
            changed,
            link,
            secrets,
        }
    }

    /// Waits until the session signals news `times` times in all, then
    /// polls; panics after a few seconds.
    pub(crate) fn wait_for_jobs(&mut self, times: usize) -> Vec<Event> {
        let mut events = Vec::new();
        for _ in 0..500 {
            if self.changed.load(Ordering::SeqCst) >= times {
                events.extend(self.send(Intent::Poll));
                // An activity signals its progress too.
                if !self.session.activities().iter().any(|a| a.state.runs()) {
                    return events;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the job didn't finish");
    }

    /// The activity started last.
    pub(crate) fn activity(&self) -> Activity {
        self.session.activities().remove(0)
    }

    /// Puts a map file at `path`.
    pub(crate) fn save_map(&self, scene: &Scene, path: &Path) {
        self.repository.save(scene, path).unwrap();
    }

    /// Whether the session saved a map to `path`.
    pub(crate) fn repository_has(&self, path: &Path) -> bool {
        self.repository.load(path).is_ok()
    }

    /// The map stored at `path`.
    pub(crate) fn stored(&self, path: &str) -> Scene {
        self.repository.load(Path::new(path)).unwrap()
    }

    /// From now on, writing files fails.
    pub(crate) fn break_storage(&self) {
        self.broken.store(true, Ordering::Relaxed);
    }

    /// Sends `intent`; returns whether it was used and what came out.
    pub(crate) fn dispatch(&mut self, intent: Intent) -> (Handled, Vec<Event>) {
        let mut cx = Context {
            ids: &mut self.ids,
            library: &PackLibrary,
            assets: &NoAssets,
            view_size: Point::new(640.0, 480.0),
            snap: SnapSettings::default(),
        };
        let handled = self.session.dispatch(intent, &mut cx);
        let events = std::iter::from_fn(|| self.session.next_event()).collect();
        (handled, events)
    }

    /// Runs `f` with what the UI shows the session.
    pub(crate) fn look<R>(&self, f: impl FnOnce(&Session, &ViewContext) -> R) -> R {
        let view = ViewContext {
            assets: &NoAssets,
            view_size: Point::new(640.0, 480.0),
            snap: SnapSettings::default(),
        };
        f(&self.session, &view)
    }

    pub(crate) fn send(&mut self, intent: Intent) -> Vec<Event> {
        self.dispatch(intent).1
    }

    /// An unsaved change: an object placed.
    pub(crate) fn edit(&mut self) {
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

    pub(crate) fn objects(&self) -> usize {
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

#[test]
fn saving_a_saved_map_writes_its_file_and_save_as_asks_again() {
    let mut f = Fixture::new();
    f.send(Intent::SaveMap);
    f.send(Intent::Answer(Answer::Path(Some("/maps/keep".into()))));
    f.edit();
    assert_eq!(f.send(Intent::SaveMap), vec![], "no question");
    let saved = f.repository.load(Path::new("/maps/keep.slothmap")).unwrap();
    assert_eq!(saved.objects.len(), 1);
    assert!(!f.session.document().is_dirty());
    assert_eq!(
        f.session.take_status().as_deref(),
        Some("Saved to /maps/keep.slothmap")
    );
    let asked = f.send(Intent::SaveMapAs);
    assert!(matches!(
        asked.as_slice(),
        [Event::AskPath(PathRequest::Save { .. })]
    ));
}

#[test]
fn a_failed_save_is_reported_and_stops_what_came_next() {
    let mut f = Fixture::new();
    f.edit();
    f.break_storage();
    f.send(Intent::NewMap(Point::new(5.0, 5.0)));
    f.send(Intent::Answer(Answer::SaveChanges(SaveChoice::Save)));
    let failed = f.send(Intent::Answer(Answer::Path(Some("/maps/cave".into()))));
    let [Event::Error { title, message }] = failed.as_slice() else {
        panic!("reports the failure: {failed:?}");
    };
    assert_eq!(title, "Could not save map");
    assert!(message.contains("disk full"), "{message}");
    assert_eq!(f.objects(), 1, "the map stays open");
}

#[test]
fn a_failed_autosave_says_so() {
    let mut f = Fixture::new();
    f.edit();
    f.break_storage();
    f.send(Intent::AutosaveTick);
    let status = f.session.take_status().unwrap_or_default();
    assert!(status.starts_with("Autosave failed: "), "{status}");
}

#[test]
fn another_tool_s_map_opens_as_a_new_unsaved_map() {
    let mut f = Fixture::new();
    let asked = f.send(Intent::OpenMap);
    let [Event::AskPath(PathRequest::Open { filters })] = asked.as_slice() else {
        panic!("{asked:?}");
    };
    assert_eq!(filters[1].extensions, vec!["other".to_string()]);
    f.send(Intent::Answer(Answer::Path(Some(
        "/maps/Keep.OTHER".into(),
    ))));
    assert_eq!(f.session.document().scene().name, "Keep");
    assert_eq!(f.session.document().path(), None, "saved to a new file");
    assert_eq!(
        f.session.take_status().as_deref(),
        Some("Imported /maps/Keep.OTHER – 2 trees left out")
    );
}

#[test]
fn a_copy_that_cannot_be_restored_is_reported_and_the_next_offered() {
    let mut f = Fixture::new();
    let mut ids = SequentialIdGenerator::default();
    for name in ["Cave", "Tower"] {
        let mut scene = new_scene(&mut ids);
        scene.name = name.into();
        f.recovery.store(name, None, &scene).unwrap();
    }
    f.send(Intent::OfferRecoveries);
    f.recovery.remove("Cave").unwrap();
    let next = f.send(Intent::Answer(Answer::Restore(true)));
    let status = f.session.take_status().unwrap_or_default();
    assert!(status.starts_with("Could not restore “Cave”"), "{status}");
    assert!(
        matches!(next.as_slice(), [Event::AskRestore { map, .. }] if map == "Tower"),
        "{next:?}"
    );
}

#[test]
fn replacing_the_map_forgets_the_selection() {
    let mut f = Fixture::new();
    f.edit();
    let id = f.session.document().scene().objects[0].id;
    f.session.selection_mut().set([id]);
    f.session
        .replace_document(Document::new(new_scene(&mut f.ids)));
    assert!(f.session.selection().is_empty());
}
