//! Map collections (ADR-0119): the maps of a campaign in nested categories,
//! shown beside the map. Switching between them is quick and asks nothing:
//! the map left is set aside with its undo steps, view and unsaved changes
//! (which have a recovery copy), and saved or asked about later.

use std::{
    collections::{HashSet, VecDeque},
    path::{Path, PathBuf},
};

use mapsloth_application::{
    autosave::Autosave,
    camera::Camera,
    document::{Document, new_scene_of},
    ports::{IdGenerator, RepositoryError},
};
use mapsloth_domain::{
    collection::{Category, Collection, Entry},
    geometry::Point,
    id::{CategoryId, SceneId},
};

use crate::{
    After, Context, Event, FileFilter, PathRequest, Pending, Session,
    files::{MAP_EXTENSION, map_filter},
};

/// Collections' files.
const EXTENSION: &str = "slothcollection";

/// How many maps without unsaved changes stay in memory once they are left,
/// to be back at once.
const WARM: usize = 4;

/// What a file's name can't have on one system or another.
const NOT_IN_NAMES: [char; 9] = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];

/// A map left for another one of the collection.
pub(crate) struct Aside {
    document: Document,
    autosave: Autosave,
    camera: Option<Camera>,
}

impl Aside {
    /// `document`, seen as a whole.
    pub(crate) fn new(document: Document, autosave: Autosave) -> Self {
        Self {
            document,
            autosave,
            camera: None,
        }
    }

    pub(crate) fn document(&self) -> &Document {
        &self.document
    }
}

/// The open collection.
struct Open {
    path: PathBuf,
    collection: Collection,
    picked: Entry,
    folded: HashSet<CategoryId>,
    missing: HashSet<PathBuf>,
}

impl Open {
    fn root(&self) -> CategoryId {
        self.collection.root().id
    }

    /// The category what is added goes to: the picked one, or the picked
    /// map's.
    fn target(&self) -> CategoryId {
        match &self.picked {
            Entry::Category(id) => *id,
            map => self
                .collection
                .parent(map)
                .map_or_else(|| self.root(), |c| c.id),
        }
    }

    /// The rows shown: each category, then what is in it unless it is
    /// folded.
    fn rows(&self) -> Vec<(usize, Entry)> {
        let mut out = Vec::new();
        self.push_rows(self.collection.root(), 0, &mut out);
        out
    }

    fn push_rows(&self, category: &Category, depth: usize, out: &mut Vec<(usize, Entry)>) {
        out.push((depth, Entry::Category(category.id)));
        if self.folded.contains(&category.id) {
            return;
        }
        for c in &category.categories {
            self.push_rows(c, depth + 1, out);
        }
        out.extend(
            category
                .maps
                .iter()
                .map(|m| (depth + 1, Entry::Map(m.file.clone()))),
        );
    }
}

/// The open collection and the maps set aside.
#[derive(Default)]
pub(crate) struct Collections {
    open: Option<Open>,
    /// The one left last at the end.
    aside: VecDeque<Aside>,
}

/// A row of the collection: a category or a map.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct CollectionRow {
    /// The category's name, or the map's (its file's).
    pub name: String,
    /// Small text after it: how many maps, or that the map is unsaved or
    /// missing.
    pub meta: String,
    /// How deep it is (the collection itself, first: 0).
    pub depth: u32,
    /// A category, not a map.
    pub category: bool,
    /// A category whose content is hidden.
    pub folded: bool,
    /// The map shown.
    pub current: bool,
    /// Picked: what the buttons work on, and where maps are added.
    pub picked: bool,
    /// A map whose file isn't there.
    pub missing: bool,
}

/// The open collection.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct CollectionView {
    /// Its rows, itself first.
    pub rows: Vec<CollectionRow>,
    /// The picked category's or map's name.
    pub picked: String,
    /// The picked one is a category: it can be renamed.
    pub category_picked: bool,
    /// It can be moved and taken out (not the collection itself).
    pub movable: bool,
    /// It is a missing map: it can be located.
    pub missing: bool,
    /// Every category, for moving the picked one ("City › Sewers").
    pub categories: Vec<String>,
    /// The one of them the picked one is in.
    pub parent: usize,
    /// How many maps have unsaved changes.
    pub unsaved: usize,
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn maps_text(count: usize) -> String {
    match count {
        1 => "1 map".into(),
        n => format!("{n} maps"),
    }
}

/// `typed` as a map file's name, if it can be one everywhere.
fn file_name(typed: &str) -> Option<&str> {
    let name = typed.trim();
    let fine = !name.is_empty()
        && !name.starts_with('.')
        && !name.ends_with('.')
        && name.len() <= 200
        && !name
            .chars()
            .any(|c| c.is_control() || NOT_IN_NAMES.contains(&c));
    fine.then_some(name)
}

impl Session {
    /// The open collection, as the UIs show it.
    pub fn collection_view(&self) -> Option<CollectionView> {
        let open = self.collections.open.as_ref()?;
        let c = &open.collection;
        let rows = open
            .rows()
            .into_iter()
            .map(|(depth, entry)| self.collection_row(open, depth, &entry))
            .collect();
        let categories = c.categories();
        let parent = c.parent(&open.picked).map(|p| p.id);
        let mut names: Vec<&str> = Vec::new();
        let mut paths = Vec::new();
        for (depth, category) in &categories {
            names.truncate(*depth);
            names.push(&category.name);
            // The collection's own name says nothing in front of the others.
            paths.push(names[usize::from(*depth > 0)..].join(" › "));
        }
        Some(CollectionView {
            rows,
            picked: match &open.picked {
                Entry::Category(id) => c.category(*id).map(|c| c.name.clone()).unwrap_or_default(),
                Entry::Map(file) => stem(file),
            },
            category_picked: matches!(open.picked, Entry::Category(_)),
            movable: parent.is_some(),
            missing: matches!(&open.picked, Entry::Map(file) if open.missing.contains(file)),
            parent: categories
                .iter()
                .position(|(_, c)| Some(c.id) == parent)
                .unwrap_or(0),
            categories: paths,
            unsaved: self.unsaved_maps(),
        })
    }

    fn collection_row(&self, open: &Open, depth: usize, entry: &Entry) -> CollectionRow {
        let mut row = CollectionRow {
            name: String::new(),
            meta: String::new(),
            depth: u32::try_from(depth).unwrap_or(u32::MAX),
            category: false,
            folded: false,
            current: false,
            picked: open.picked == *entry,
            missing: false,
        };
        match entry {
            Entry::Category(id) => {
                if let Some(category) = open.collection.category(*id) {
                    row.name.clone_from(&category.name);
                    row.meta = maps_text(category.map_count());
                }
                row.category = true;
                row.folded = open.folded.contains(id);
            }
            Entry::Map(file) => {
                row.name = stem(file);
                row.missing = open.missing.contains(file);
                row.current = self.document.path() == Some(file);
                let unsaved = if row.current {
                    self.document.is_dirty()
                } else {
                    self.aside(file).is_some_and(|a| a.document.is_dirty())
                };
                row.meta = match (unsaved, row.missing) {
                    (true, _) => "unsaved".into(),
                    (false, true) => "missing".into(),
                    _ => String::new(),
                };
            }
        }
        row
    }

    /// The open collection's file.
    pub(crate) fn collection_path(&self) -> Option<&Path> {
        self.collections.open.as_ref().map(|o| o.path.as_path())
    }

    /// The files of the collection's maps.
    pub(crate) fn collection_maps(&self) -> Vec<PathBuf> {
        let open = self.collections.open.as_ref();
        open.map(|o| o.collection.maps().iter().map(|m| m.file.clone()).collect())
            .unwrap_or_default()
    }

    fn aside(&self, path: &Path) -> Option<&Aside> {
        let aside = &self.collections.aside;
        aside.iter().find(|a| a.document.path() == Some(path))
    }

    /// How many maps have unsaved changes, the open one included if it has
    /// a file.
    fn unsaved_maps(&self) -> usize {
        let aside = self.collections.aside.iter().map(|a| &a.document);
        aside
            .chain([&self.document])
            .filter(|d| d.path().is_some() && d.is_dirty())
            .count()
    }

    /// Whether "Save all" has something to save, and whether a collection
    /// is open (for the command registry).
    pub(crate) fn collection_state(&self) -> (bool, bool) {
        (self.unsaved_maps() > 0, self.collections.open.is_some())
    }

    // Opening, creating, closing.

    fn collection_filter() -> FileFilter {
        FileFilter {
            name: "Map collection".into(),
            extensions: vec![EXTENSION.into()],
        }
    }

    pub(crate) fn new_collection(&mut self) {
        let request = PathRequest::Save {
            suggested: format!("Campaign.{EXTENSION}"),
            filter: Self::collection_filter(),
        };
        self.ask(Event::AskPath(request), Pending::NewCollection);
    }

    pub(crate) fn new_collection_picked(&mut self, mut path: PathBuf, ids: &mut dyn IdGenerator) {
        if path.extension().is_none() {
            path.set_extension(EXTENSION);
        }
        let collection = Collection::new(CategoryId(ids.next_id()), stem(&path));
        match self.ports.collections.save(&collection, &path) {
            Ok(()) => {
                self.set_status(format!("New collection in {}", path.display()));
                self.set_collection(path, collection);
            }
            Err(e) => self.fail(
                "Could not create the collection",
                format!("{}: {e}", path.display()),
            ),
        }
    }

    pub(crate) fn open_collection(&mut self) {
        let filters = vec![Self::collection_filter()];
        self.ask(
            Event::AskPath(PathRequest::Open { filters }),
            Pending::OpenCollection,
        );
    }

    /// Opens the collection in `path`; a packed one is unpacked beside it
    /// first.
    pub(crate) fn open_collection_picked(&mut self, path: &Path) {
        let store = &self.ports.collections;
        let opened = store.unpack(path).and_then(|unpacked| {
            let file = unpacked.clone().unwrap_or_else(|| path.to_path_buf());
            Ok((store.load(&file)?, file, unpacked.is_some()))
        });
        match opened {
            Ok((collection, file, unpacked)) => {
                let folder = file.parent().unwrap_or(&file).display();
                self.set_status(if unpacked {
                    format!("Unpacked the collection into {folder}")
                } else {
                    format!("Opened the collection {}", file.display())
                });
                self.set_collection(file, collection);
            }
            Err(e) => self.fail(
                "Could not open the collection",
                format!("{}: {e}", path.display()),
            ),
        }
    }

    pub(crate) fn pack_collection(&mut self) {
        let Some(path) = self.collection_path() else {
            return;
        };
        let request = PathRequest::Save {
            suggested: format!("{} (packed).{EXTENSION}", stem(path)),
            filter: Self::collection_filter(),
        };
        self.ask(Event::AskPath(request), Pending::PackCollection);
    }

    pub(crate) fn pack_collection_picked(&mut self, mut to: PathBuf) {
        let Some(open) = &self.collections.open else {
            return;
        };
        if to.extension().is_none() {
            to.set_extension(EXTENSION);
        }
        if to == open.path {
            self.fail(
                "Could not pack the collection",
                "That is the collection itself: choose another name for the packed file.".into(),
            );
            return;
        }
        let all = open.collection.maps().len();
        match self
            .ports
            .collections
            .pack(&open.collection, &open.path, &to)
        {
            Ok(left_out) => {
                let mut status = format!(
                    "Packed {} into {}",
                    maps_text(all.saturating_sub(left_out)),
                    to.display()
                );
                if left_out > 0 {
                    status += &format!(" – {} missing", maps_text(left_out));
                }
                let unsaved = self.unsaved_in_collection();
                if unsaved > 0 {
                    status += &format!(" – {} as last saved", maps_text(unsaved));
                }
                self.set_status(status);
            }
            Err(e) => self.fail(
                "Could not pack the collection",
                format!("{}: {e}", to.display()),
            ),
        }
    }

    /// How many of the collection's maps have unsaved changes.
    fn unsaved_in_collection(&self) -> usize {
        let aside = self.collections.aside.iter().map(|a| &a.document);
        let maps = self.collection_maps();
        aside
            .chain([&self.document])
            .filter(|d| d.is_dirty() && d.path().is_some_and(|p| maps.iter().any(|m| m == p)))
            .count()
    }

    /// Opens the collection the last run had open, if it is still there.
    pub(crate) fn restore_collection(&mut self, path: &Path) {
        match self.ports.collections.load(path) {
            Ok(collection) => self.set_collection(path.to_path_buf(), collection),
            Err(e) => self.set_status(format!(
                "Could not open the collection {}: {e}",
                path.display()
            )),
        }
    }

    fn set_collection(&mut self, path: PathBuf, collection: Collection) {
        self.collections.open = Some(Open {
            path,
            picked: Entry::Category(collection.root().id),
            collection,
            folded: HashSet::new(),
            missing: HashSet::new(),
        });
        self.look_for_maps();
    }

    pub(crate) fn close_collection(&mut self) {
        let Some(open) = self.collections.open.take() else {
            return;
        };
        let name = &open.collection.root().name;
        let aside = &self.collections.aside;
        let status = match aside.iter().filter(|a| a.document.is_dirty()).count() {
            0 => format!("Closed “{name}”"),
            n => format!(
                "Closed “{name}” – {} with unsaved changes stay open in the background",
                maps_text(n)
            ),
        };
        self.set_status(status);
    }

    // The maps shown and set aside.

    /// Whether the open map can be left without asking: it is one of the
    /// collection.
    pub(crate) fn may_set_aside(&self) -> bool {
        let open = self.collections.open.as_ref();
        self.document
            .path()
            .is_some_and(|p| open.is_some_and(|o| o.collection.contains(p)))
    }

    /// The map in `path` as it was set aside, else as it is stored.
    pub(crate) fn fetch(&mut self, path: &Path) -> Result<Aside, RepositoryError> {
        match self.take_aside(path) {
            Some(aside) => Ok(aside),
            None => Document::open(self.ports.repository.as_ref(), path)
                .map(|d| Aside::new(d, Autosave::default())),
        }
    }

    pub(crate) fn take_aside(&mut self, path: &Path) -> Option<Aside> {
        let aside = &mut self.collections.aside;
        let at = aside.iter().position(|a| a.document.path() == Some(path))?;
        aside.remove(at)
    }

    /// Shows `next` in place of the open map, whose changes were dealt with.
    pub(crate) fn show_aside(&mut self, next: Aside) {
        self.set_document(next.document);
        self.autosave = next.autosave;
        self.camera = next.camera;
    }

    /// Shows `next`; the open map is set aside if it is one of the
    /// collection.
    pub(crate) fn switch_to(&mut self, next: Aside) {
        if !self.may_set_aside() {
            self.show_aside(next);
            return;
        }
        // Its unsaved changes get their recovery copy now: nothing happens
        // to it until it is shown again.
        self.autosave_tick();
        let camera = self.camera;
        let left = std::mem::replace(&mut self.document, next.document);
        let left = Aside {
            document: left,
            autosave: std::mem::replace(&mut self.autosave, next.autosave),
            camera,
        };
        self.forget_view();
        self.camera = next.camera;
        self.put_aside(left);
    }

    /// Sets `map` aside; of those without unsaved changes the oldest go.
    fn put_aside(&mut self, map: Aside) {
        let aside = &mut self.collections.aside;
        aside.push_back(map);
        let clean = aside.iter().filter(|a| !a.document.is_dirty()).count();
        if clean > WARM
            && let Some(oldest) = aside.iter().position(|a| !a.document.is_dirty())
        {
            aside.remove(oldest);
        }
    }

    /// Puts back what [`fetch`](Self::fetch) got but nobody shows.
    pub(crate) fn keep_aside(&mut self, map: Aside) {
        if map.document.is_dirty() {
            self.put_aside(map);
        }
    }

    /// The collection's map with this scene id, but for the open one.
    pub(crate) fn find_in_collection(&self, scene: SceneId) -> Option<PathBuf> {
        self.collection_maps().into_iter().find(|path| {
            self.document.path() != Some(path)
                && match self.aside(path) {
                    Some(aside) => aside.document.scene().id == scene,
                    None => self
                        .ports
                        .repository
                        .load(path)
                        .is_ok_and(|s| s.id == scene),
                }
        })
    }

    /// Shows a map set aside with unsaved changes, if there is one, in
    /// place of the open one, whose changes were dealt with.
    pub(crate) fn show_unsaved_aside(&mut self) -> bool {
        let aside = &mut self.collections.aside;
        let unsaved = aside.iter().position(|a| a.document.is_dirty());
        let next = unsaved.and_then(|at| aside.remove(at));
        next.map(|next| self.show_aside(next)).is_some()
    }

    /// The open map was saved to `path`: an older state of that file set
    /// aside is obsolete.
    pub(crate) fn map_saved(&mut self, path: &Path) {
        if let Some(mut old) = self.take_aside(path) {
            let store = self.ports.recovery.as_ref();
            let _ = old.autosave.discard(&old.document, store);
        }
        self.look_for_maps();
    }

    /// Saves every map with unsaved changes that has a file.
    pub(crate) fn save_all_maps(&mut self) {
        let mut saved = 0;
        let mut failed = Vec::new();
        let (repository, recovery) = (&self.ports.repository, &self.ports.recovery);
        let aside = self.collections.aside.iter_mut();
        let aside = aside.map(|a| (&mut a.document, &mut a.autosave));
        for (document, autosave) in aside.chain([(&mut self.document, &mut self.autosave)]) {
            let path = document.path().map(Path::to_path_buf);
            let Some(path) = path.filter(|_| document.is_dirty()) else {
                continue;
            };
            match document.save_as(repository.as_ref(), &path) {
                Ok(()) => {
                    saved += 1;
                    let _ = autosave.discard(document, recovery.as_ref());
                }
                Err(e) => failed.push(format!("{}: {e}", stem(&path))),
            }
        }
        self.look_for_maps();
        self.set_status(format!("Saved {}", maps_text(saved)));
        if !failed.is_empty() {
            self.fail("Could not save every map", failed.join("\n"));
        }
    }

    /// Goes to the map in `path` (asking about the open one's changes
    /// first, if it isn't one of the collection).
    fn go_to_map(&mut self, path: PathBuf, cx: &mut Context) {
        if self.document.path() == Some(&path) {
            return;
        }
        self.settle(cx);
        if self.may_set_aside() {
            self.show_map(&path);
        } else {
            self.confirm(After::Switch(path), cx);
        }
    }

    /// Shows the map in `path`.
    pub(crate) fn show_map(&mut self, path: &Path) {
        match self.fetch(path) {
            Ok(next) => {
                self.switch_to(next);
                self.set_status(format!("Opened {}", path.display()));
            }
            Err(e) => {
                self.look_for_maps();
                self.fail("Could not open map", format!("{}: {e}", path.display()));
            }
        }
    }

    // Changing the collection: stored at once.

    /// Notes which of the collection's maps aren't where they were.
    fn look_for_maps(&mut self) {
        let store = &self.ports.collections;
        if let Some(open) = &mut self.collections.open {
            open.missing = open
                .collection
                .maps()
                .iter()
                .filter(|m| !store.exists(&m.file))
                .map(|m| m.file.clone())
                .collect();
        }
    }

    /// Changes the collection with `change` and stores it. If that fails it
    /// stays as it was; `false` too if `change` says it changed nothing.
    fn change_collection(&mut self, change: impl FnOnce(&mut Open) -> bool) -> bool {
        let Some(open) = &mut self.collections.open else {
            return false;
        };
        let before = (open.collection.clone(), open.picked.clone());
        if !change(open) {
            return false;
        }
        if let Err(e) = self.ports.collections.save(&open.collection, &open.path) {
            let message = format!("{}: {e}", open.path.display());
            (open.collection, open.picked) = before;
            self.fail("Could not save the collection", message);
            return false;
        }
        self.look_for_maps();
        true
    }

    pub(crate) fn pick_collection_row(&mut self, row: usize, cx: &mut Context) {
        self.look_for_maps();
        let Some(open) = &mut self.collections.open else {
            return;
        };
        let Some((_, entry)) = open.rows().into_iter().nth(row) else {
            return;
        };
        open.picked = entry.clone();
        let Entry::Map(path) = entry else { return };
        // A missing map set aside is still in memory.
        if open.missing.contains(&path) && self.aside(&path).is_none() {
            if self.document.path() != Some(&path) {
                self.set_status(format!(
                    "{} isn't there any more – locate it, or take it out of the collection",
                    path.display()
                ));
            }
            return;
        }
        self.go_to_map(path, cx);
    }

    pub(crate) fn fold_collection_row(&mut self, row: usize) {
        let Some(open) = &mut self.collections.open else {
            return;
        };
        if let Some((_, Entry::Category(id))) = open.rows().into_iter().nth(row)
            && !open.folded.remove(&id)
        {
            open.folded.insert(id);
        }
    }

    pub(crate) fn new_map_in_collection(&mut self, name: &str, size: Point, cx: &mut Context) {
        let Some(folder) = self.collection_path().and_then(Path::parent) else {
            return;
        };
        let Some(name) = file_name(name) else {
            self.set_status(format!("“{name}” can't be a file's name"));
            return;
        };
        let path = folder.join(format!("{name}.{MAP_EXTENSION}"));
        if self.ports.collections.exists(&path) {
            self.set_status(format!(
                "There is a map {} already – add it, or choose another name",
                path.display()
            ));
            return;
        }
        let mut scene = new_scene_of(cx.ids, size);
        scene.name = name.to_string();
        if let Err(e) = self.ports.repository.save(&scene, &path) {
            self.fail("Could not save map", format!("{}: {e}", path.display()));
            return;
        }
        if self.add_to_collection(vec![path.clone()]) {
            self.go_to_map(path, cx);
        }
    }

    pub(crate) fn add_maps_to_collection(&mut self) {
        if self.collections.open.is_some() {
            let filter = map_filter();
            self.ask(Event::AskMaps { filter }, Pending::CollectionMaps);
        }
    }

    pub(crate) fn collection_maps_picked(&mut self, paths: Vec<PathBuf>) {
        if !paths.is_empty() {
            self.add_to_collection(paths);
        }
    }

    pub(crate) fn add_open_map_to_collection(&mut self, cx: &mut Context) {
        if self.collections.open.is_none() {
            return;
        }
        if self.document.path().is_none() {
            self.save(false, After::AddToCollection, cx);
        } else {
            self.add_shown_map();
        }
    }

    /// Adds the open map, which has a file.
    pub(crate) fn add_shown_map(&mut self) {
        if let Some(path) = self.document.path().map(Path::to_path_buf) {
            self.add_to_collection(vec![path]);
        }
    }

    /// Adds these maps to the picked category and picks the last one.
    fn add_to_collection(&mut self, paths: Vec<PathBuf>) -> bool {
        let (mut added, all) = (0, paths.len());
        let changed = self.change_collection(|open| {
            let to = open.target();
            for path in paths {
                if open.collection.add_map(path.clone(), to) {
                    open.picked = Entry::Map(path);
                    open.folded.remove(&to);
                    added += 1;
                }
            }
            added > 0
        });
        if changed {
            self.set_status(format!("Added {} to the collection", maps_text(added)));
        } else if added == 0 {
            let which = if all == 1 {
                "That map is"
            } else {
                "Those maps are"
            };
            self.set_status(format!("{which} in the collection already"));
        }
        changed
    }

    pub(crate) fn add_collection_category(&mut self, name: &str, ids: &mut dyn IdGenerator) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let id = CategoryId(ids.next_id());
        self.change_collection(|open| {
            let to = open.target();
            open.picked = Entry::Category(id);
            open.folded.remove(&to);
            open.collection.add_category(id, name, to)
        });
    }

    pub(crate) fn rename_collection_category(&mut self, name: &str) {
        let name = name.trim();
        self.change_collection(|open| {
            let Entry::Category(id) = open.picked else {
                return false;
            };
            let same = open.collection.category(id).is_none_or(|c| c.name == name);
            if name.is_empty() || same {
                return false;
            }
            open.collection.rename(id, name);
            true
        });
    }

    pub(crate) fn move_in_collection(&mut self, category: usize) {
        self.change_collection(|open| {
            let to = open
                .collection
                .categories()
                .get(category)
                .map(|(_, c)| c.id);
            let moved = to.is_some_and(|to| open.collection.move_to(&open.picked, to));
            if let (true, Some(to)) = (moved, to) {
                open.folded.remove(&to);
            }
            moved
        });
    }

    pub(crate) fn step_in_collection(&mut self, steps: i32) {
        self.change_collection(|open| {
            let up = steps > 0;
            (0..steps.unsigned_abs())
                .take_while(|_| open.collection.step(&open.picked, up))
                .count()
                > 0
        });
    }

    pub(crate) fn remove_from_collection(&mut self) {
        let mut name = String::new();
        let removed = self.change_collection(|open| {
            let Some(parent) = open.collection.parent(&open.picked).map(|c| c.id) else {
                return false;
            };
            let entry = std::mem::replace(&mut open.picked, Entry::Category(parent));
            if let Entry::Map(file) = &entry {
                name = stem(file);
            }
            open.collection.remove(&entry)
        });
        if removed && !name.is_empty() {
            self.set_status(format!(
                "Took “{name}” out of the collection; its file stays"
            ));
        }
    }

    pub(crate) fn locate_collection_map(&mut self) {
        let picked = self.collections.open.as_ref().map(|o| o.picked.clone());
        if let Some(Entry::Map(path)) = picked {
            let filters = vec![map_filter()];
            self.ask(
                Event::AskPath(PathRequest::Open { filters }),
                Pending::LocateMap(path),
            );
        }
    }

    pub(crate) fn collection_map_located(&mut self, from: &Path, to: PathBuf) {
        let located = self.change_collection(|open| {
            let changed = open.collection.relocate(from, to.clone());
            if changed {
                open.picked = Entry::Map(to);
            }
            changed
        });
        if !located {
            self.set_status("That map is in the collection already".into());
        }
    }

    /// Shows `document`, restored from recovery copy `key`; whether the
    /// next copy can be restored too: this one can be set aside for it.
    pub(crate) fn restored(&mut self, document: Document, key: &str) -> bool {
        self.switch_to(Aside::new(document, Autosave::restored(key)));
        self.may_set_aside()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_map_s_name_has_to_be_a_file_s_on_every_system() {
        assert_eq!(file_name(" The gate "), Some("The gate"));
        for bad in ["", "  ", ".hidden", "a/b", "a\\b", "what?", "end.", "a\nb"] {
            assert_eq!(file_name(bad), None, "{bad:?}");
        }
    }
}
