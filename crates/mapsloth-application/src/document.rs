//! Use case: the open map document — create, open, save, edit, and track
//! unsaved changes.

use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use mapsloth_domain::{
    color::{Appearance, Color},
    command::{AddFillCommand, CommandError, PlaceObjectCommand},
    fill::Fill,
    geometry::{Point, Transform},
    id::{FillId, LayerId, ObjectId, SceneId},
    scene::{ContentHash, Grid, Layer, LayerKind, PlacedObject, Scene},
};

use crate::{
    editor::SceneEditor,
    ports::{IdGenerator, RepositoryError, SceneRepository},
};

/// Default size of a new map, in grid cells.
pub const NEW_MAP_SIZE: Point = Point::new(40.0, 30.0);

/// A new, empty map with the standard layers (bottom to top): floor,
/// objects, overhead, GM.
pub fn new_scene(ids: &mut dyn IdGenerator) -> Scene {
    new_scene_of(ids, NEW_MAP_SIZE)
}

/// A new, empty map of `size` cells with the standard layers.
pub fn new_scene_of(ids: &mut dyn IdGenerator, size: Point) -> Scene {
    let layers = [
        ("Floor", LayerKind::Raster),
        ("Objects", LayerKind::Objects),
        ("Overhead", LayerKind::Overhead),
        ("GM", LayerKind::Gm),
    ]
    .into_iter()
    .map(|(name, kind)| Layer::new(LayerId(ids.next_id()), name, kind))
    .collect();
    Scene::new(
        SceneId(ids.next_id()),
        "Untitled map",
        Grid::default(),
        size,
        layers,
    )
}

static GENERATIONS: AtomicU64 = AtomicU64::new(1);

/// The map being edited, where it's stored, and whether it has unsaved changes.
#[derive(Debug)]
pub struct Document {
    editor: SceneEditor,
    /// Layer new objects go on, if it holds objects (else the first object layer).
    target_layer: Option<LayerId>,
    path: Option<PathBuf>,
    saved_revision: u64,
    generation: u64,
}

/// Why saving failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveError {
    /// The document was never saved; use [`Document::save_as`].
    NoPath,
    /// The repository failed.
    Repository(RepositoryError),
}

impl Document {
    /// A document for a scene that isn't stored anywhere yet.
    pub fn new(scene: Scene) -> Self {
        Self {
            editor: SceneEditor::new(scene),
            target_layer: None,
            path: None,
            saved_revision: 0,
            generation: GENERATIONS.fetch_add(1, Ordering::Relaxed),
        }
    }

    /// A document restored from a recovery copy: it belongs to `original`
    /// (if any) and counts as unsaved until it is saved.
    pub fn recovered(scene: Scene, original: Option<PathBuf>) -> Self {
        let mut doc = Self::new(scene);
        doc.path = original;
        doc.saved_revision = u64::MAX;
        doc
    }

    /// Opens the scene stored at `path`.
    pub fn open(repository: &dyn SceneRepository, path: &Path) -> Result<Self, RepositoryError> {
        let mut doc = Self::new(repository.load(path)?);
        doc.path = Some(path.to_path_buf());
        Ok(doc)
    }

    /// Saves to the path the document was opened from or last saved to.
    pub fn save(&mut self, repository: &dyn SceneRepository) -> Result<(), SaveError> {
        let path = self.path.clone().ok_or(SaveError::NoPath)?;
        self.save_as(repository, &path)
            .map_err(SaveError::Repository)
    }

    /// Saves to `path` and remembers it for later saves.
    pub fn save_as(
        &mut self,
        repository: &dyn SceneRepository,
        path: &Path,
    ) -> Result<(), RepositoryError> {
        repository.save(self.editor.scene(), path)?;
        self.path = Some(path.to_path_buf());
        self.saved_revision = self.editor.revision();
        Ok(())
    }

    /// The scene and its undo history.
    pub fn editor(&self) -> &SceneEditor {
        &self.editor
    }

    /// The scene and its undo history, for editing.
    pub fn editor_mut(&mut self) -> &mut SceneEditor {
        &mut self.editor
    }

    /// The current scene.
    pub fn scene(&self) -> &Scene {
        self.editor.scene()
    }

    /// Where the document is stored, if anywhere.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Whether there are changes since the last save (or since creation).
    pub fn is_dirty(&self) -> bool {
        self.editor.revision() != self.saved_revision
    }

    /// Unique per document instance. Together with the editor's revision it
    /// identifies a scene state, e.g. for render caches.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Display title: file name (or map name), `*` if unsaved.
    pub fn title(&self) -> String {
        let name = match &self.path {
            Some(p) => p.file_stem().map_or_else(
                || p.display().to_string(),
                |s| s.to_string_lossy().into_owned(),
            ),
            None => self.scene().name.clone(),
        };
        if self.is_dirty() {
            format!("{name} *")
        } else {
            name
        }
    }

    /// Places `asset` centered at `position` with `appearance` on top of the
    /// first object layer.
    pub fn place_object(
        &mut self,
        ids: &mut dyn IdGenerator,
        asset: ContentHash,
        position: Point,
        appearance: Appearance,
    ) -> Result<ObjectId, CommandError> {
        self.place_object_with(ids, asset, Transform::at(position), appearance)
    }

    /// Places `asset` with `transform` and `appearance` on top of the first
    /// object layer.
    pub fn place_object_with(
        &mut self,
        ids: &mut dyn IdGenerator,
        asset: ContentHash,
        transform: Transform,
        appearance: Appearance,
    ) -> Result<ObjectId, CommandError> {
        let layer = self.object_layer()?;
        place_object(&mut self.editor, ids, layer, asset, transform, appearance)
    }
}

/// Places `asset` with `transform` and `appearance` on top of `layer`.
pub fn place_object(
    editor: &mut SceneEditor,
    ids: &mut dyn IdGenerator,
    layer: LayerId,
    asset: ContentHash,
    transform: Transform,
    appearance: Appearance,
) -> Result<ObjectId, CommandError> {
    let id = ObjectId(ids.next_id());
    let object = PlacedObject {
        id,
        layer,
        asset,
        transform,
        appearance,
        opaque: Default::default(),
    };
    editor.execute(&PlaceObjectCommand::on_top(object))?;
    Ok(id)
}

impl Document {
    /// The layer new objects go on: the target layer if it exists and holds
    /// objects, else the first object layer.
    pub fn object_layer(&self) -> Result<LayerId, CommandError> {
        let layers = &self.scene().layers;
        self.target_layer
            .filter(|id| layers.iter().any(|l| l.id == *id && l.kind.holds_objects()))
            .or_else(|| {
                layers
                    .iter()
                    .find(|l| l.kind == LayerKind::Objects)
                    .map(|l| l.id)
            })
            .ok_or(CommandError::UnknownLayer(LayerId(0)))
    }

    /// Makes `layer` the layer new objects go on.
    pub fn set_target_layer(&mut self, layer: LayerId) {
        self.target_layer = Some(layer);
    }

    /// Covers `polygon` with `texture` (repeated at `scale`) on the bottom
    /// raster layer, on top of the existing fills. One undo step.
    pub fn add_fill(
        &mut self,
        ids: &mut dyn IdGenerator,
        texture: ContentHash,
        polygon: Vec<Point>,
        scale: f64,
        tint: Option<Color>,
    ) -> Result<FillId, CommandError> {
        let layer = self
            .scene()
            .layers
            .iter()
            .find(|l| l.kind == LayerKind::Raster)
            .map(|l| l.id)
            .ok_or(CommandError::UnknownLayer(LayerId(0)))?;
        let id = FillId(ids.next_id());
        let fill = Fill {
            id,
            layer,
            polygon,
            texture,
            scale,
            tint,
            opaque: Default::default(),
        };
        self.editor.execute(&AddFillCommand { fill, at: None })?;
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, collections::HashMap};

    use super::*;
    use crate::ports::SequentialIdGenerator;

    /// In-memory repository (a fake of the driven port).
    #[derive(Default)]
    struct MemoryRepository(RefCell<HashMap<PathBuf, Scene>>);

    impl SceneRepository for MemoryRepository {
        fn load(&self, path: &Path) -> Result<Scene, RepositoryError> {
            self.0
                .borrow()
                .get(path)
                .cloned()
                .ok_or(RepositoryError::NotFound)
        }

        fn save(&self, scene: &Scene, path: &Path) -> Result<(), RepositoryError> {
            self.0
                .borrow_mut()
                .insert(path.to_path_buf(), scene.clone());
            Ok(())
        }
    }

    fn asset() -> ContentHash {
        ContentHash::parse(&format!("sha256-{}", "e".repeat(64))).unwrap()
    }

    #[test]
    fn new_scene_has_the_standard_layers() {
        let scene = new_scene(&mut SequentialIdGenerator::default());
        let kinds: Vec<LayerKind> = scene.layers.iter().map(|l| l.kind).collect();
        assert_eq!(
            kinds,
            [
                LayerKind::Raster,
                LayerKind::Objects,
                LayerKind::Overhead,
                LayerKind::Gm
            ]
        );
        assert_eq!(scene.size, NEW_MAP_SIZE);
    }

    #[test]
    fn dirty_tracking_follows_edits_saves_and_undo() {
        let mut ids = SequentialIdGenerator::default();
        let repo = MemoryRepository::default();
        let mut doc = Document::new(new_scene(&mut ids));
        assert!(!doc.is_dirty());
        assert_eq!(doc.save(&repo), Err(SaveError::NoPath));

        doc.place_object(
            &mut ids,
            asset(),
            Point::new(3.0, 4.0),
            Appearance::default(),
        )
        .unwrap();
        assert!(doc.is_dirty());
        assert_eq!(doc.title(), "Untitled map *");

        doc.save_as(&repo, Path::new("/maps/cave.slothmap"))
            .unwrap();
        assert!(!doc.is_dirty());
        assert_eq!(doc.title(), "cave");

        doc.editor_mut().undo().unwrap();
        assert!(doc.is_dirty(), "undo after saving is an unsaved change");
        doc.save(&repo).unwrap();
        assert!(!doc.is_dirty());
    }

    #[test]
    fn open_restores_the_saved_scene() {
        let mut ids = SequentialIdGenerator::default();
        let repo = MemoryRepository::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let placed = doc
            .place_object(
                &mut ids,
                asset(),
                Point::new(1.5, 2.5),
                Appearance::default(),
            )
            .unwrap();
        doc.save_as(&repo, Path::new("/maps/a.slothmap")).unwrap();

        let opened = Document::open(&repo, Path::new("/maps/a.slothmap")).unwrap();
        assert_eq!(opened.scene(), doc.scene());
        assert_eq!(opened.scene().objects[0].id, placed);
        assert!(!opened.is_dirty());
        assert_ne!(opened.generation(), doc.generation());
        assert_eq!(
            Document::open(&repo, Path::new("/maps/missing.slothmap")).unwrap_err(),
            RepositoryError::NotFound
        );
    }

    #[test]
    fn add_fill_lands_on_the_floor_layer() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let square = vec![
            Point::new(0.0, 0.0),
            Point::new(2.0, 0.0),
            Point::new(2.0, 2.0),
            Point::new(0.0, 2.0),
        ];
        let id = doc.add_fill(&mut ids, asset(), square, 1.0, None).unwrap();
        let fill = doc.scene().fill(id).unwrap();
        assert_eq!(
            doc.scene().layer(fill.layer).unwrap().kind,
            LayerKind::Raster
        );
        assert_eq!(doc.editor().undo_label(), Some("add fill"));
    }

    #[test]
    fn objects_go_on_the_target_layer_if_it_holds_objects() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let [floor, objects, overhead, _] = [0, 1, 2, 3].map(|i| doc.scene().layers[i].id);
        assert_eq!(doc.object_layer(), Ok(objects));
        doc.set_target_layer(overhead);
        assert_eq!(doc.object_layer(), Ok(overhead));
        doc.set_target_layer(floor);
        assert_eq!(
            doc.object_layer(),
            Ok(objects),
            "raster layers hold no objects"
        );
    }

    #[test]
    fn place_object_lands_on_the_object_layer() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let id = doc
            .place_object(
                &mut ids,
                asset(),
                Point::new(9.0, 9.0),
                Appearance::default(),
            )
            .unwrap();
        let object = doc.scene().object(id).unwrap();
        assert_eq!(
            doc.scene().layer(object.layer).unwrap().kind,
            LayerKind::Objects
        );
        assert_eq!(object.transform.position, Point::new(9.0, 9.0));
    }
}
