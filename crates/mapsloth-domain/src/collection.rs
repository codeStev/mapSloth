//! Map collections (ADR-0119): the maps of a campaign, grouped into nested
//! categories. A collection only names map files; the maps themselves stay
//! ordinary files of their own.

use std::path::{Path, PathBuf};

use crate::{id::CategoryId, opaque::Opaque};

/// A map in a collection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapRef {
    /// The map's file.
    pub file: PathBuf,
    /// File content the domain doesn't model.
    pub opaque: Opaque,
}

impl MapRef {
    /// The map in `file`.
    pub fn new(file: impl Into<PathBuf>) -> Self {
        Self {
            file: file.into(),
            opaque: Opaque::default(),
        }
    }

    /// What it is called: its file name without the extension.
    pub fn name(&self) -> String {
        self.file
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

/// A category: its subcategories and maps, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Category {
    /// Its id.
    pub id: CategoryId,
    /// Its name.
    pub name: String,
    /// The categories in it.
    pub categories: Vec<Category>,
    /// The maps in it (not those in its categories).
    pub maps: Vec<MapRef>,
    /// File content the domain doesn't model.
    pub opaque: Opaque,
}

impl Category {
    /// An empty category.
    pub fn new(id: CategoryId, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            categories: Vec::new(),
            maps: Vec::new(),
            opaque: Opaque::default(),
        }
    }

    fn find(&self, id: CategoryId) -> Option<&Self> {
        if self.id == id {
            return Some(self);
        }
        self.categories.iter().find_map(|c| c.find(id))
    }

    fn find_mut(&mut self, id: CategoryId) -> Option<&mut Self> {
        if self.id == id {
            return Some(self);
        }
        self.categories.iter_mut().find_map(|c| c.find_mut(id))
    }

    /// The category directly holding what `holds` looks for.
    fn holder(&self, holds: &dyn Fn(&Self) -> bool) -> Option<&Self> {
        if holds(self) {
            return Some(self);
        }
        self.categories.iter().find_map(|c| c.holder(holds))
    }

    fn holder_mut(&mut self, holds: &dyn Fn(&Self) -> bool) -> Option<&mut Self> {
        let id = self.holder(holds)?.id;
        self.find_mut(id)
    }

    /// How many maps are in it and its categories.
    pub fn map_count(&self) -> usize {
        self.maps.len() + self.categories.iter().map(Self::map_count).sum::<usize>()
    }

    fn collect_maps<'a>(&'a self, out: &mut Vec<&'a MapRef>) {
        for c in &self.categories {
            c.collect_maps(out);
        }
        out.extend(&self.maps);
    }

    fn collect_categories<'a>(&'a self, depth: usize, out: &mut Vec<(usize, &'a Self)>) {
        out.push((depth, self));
        for c in &self.categories {
            c.collect_categories(depth + 1, out);
        }
    }
}

/// Something in a collection.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Entry {
    /// A category (the collection itself is its outermost one).
    Category(CategoryId),
    /// A map, by its file.
    Map(PathBuf),
}

/// A collection: its outermost category, whose name is the collection's.
/// A map is in it once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Collection {
    root: Category,
}

fn step<T>(list: &mut [T], index: usize, up: bool) -> bool {
    let other = if up {
        index.checked_sub(1)
    } else {
        Some(index + 1).filter(|i| *i < list.len())
    };
    if let Some(other) = other {
        list.swap(index, other);
    }
    other.is_some()
}

impl Collection {
    /// An empty collection.
    pub fn new(id: CategoryId, name: impl Into<String>) -> Self {
        Self::with_root(Category::new(id, name))
    }

    /// The collection with this outermost category.
    pub fn with_root(root: Category) -> Self {
        Self { root }
    }

    /// Its outermost category.
    pub fn root(&self) -> &Category {
        &self.root
    }

    /// Category `id`.
    pub fn category(&self, id: CategoryId) -> Option<&Category> {
        self.root.find(id)
    }

    /// Every category with its depth, a category before what is in it (the
    /// outermost one, 0 deep, first).
    pub fn categories(&self) -> Vec<(usize, &Category)> {
        let mut out = Vec::new();
        self.root.collect_categories(0, &mut out);
        out
    }

    /// Every map.
    pub fn maps(&self) -> Vec<&MapRef> {
        let mut out = Vec::new();
        self.root.collect_maps(&mut out);
        out
    }

    /// Keeps only the maps `keep` says.
    pub fn retain_maps(&mut self, mut keep: impl FnMut(&MapRef) -> bool) {
        fn visit(c: &mut Category, keep: &mut dyn FnMut(&MapRef) -> bool) {
            c.categories.iter_mut().for_each(|c| visit(c, keep));
            c.maps.retain(keep);
        }
        visit(&mut self.root, &mut keep);
    }

    /// Whether the map in `file` is in it.
    pub fn contains(&self, file: &Path) -> bool {
        self.maps().iter().any(|m| m.file == file)
    }

    /// The category `entry` is directly in (`None` for the outermost one
    /// and what isn't in the collection).
    pub fn parent(&self, entry: &Entry) -> Option<&Category> {
        self.root.holder(&|c| match entry {
            Entry::Category(id) => c.categories.iter().any(|c| c.id == *id),
            Entry::Map(file) => c.maps.iter().any(|m| m.file == *file),
        })
    }

    fn parent_mut(&mut self, entry: &Entry) -> Option<&mut Category> {
        let id = self.parent(entry)?.id;
        self.root.find_mut(id)
    }

    /// Adds the map in `file` to category `to`; `false` if it is in the
    /// collection already or there is no such category.
    pub fn add_map(&mut self, file: impl Into<PathBuf>, to: CategoryId) -> bool {
        let file = file.into();
        if self.contains(&file) {
            return false;
        }
        let Some(category) = self.root.find_mut(to) else {
            return false;
        };
        category.maps.push(MapRef::new(file));
        true
    }

    /// Adds an empty category to category `to`.
    pub fn add_category(
        &mut self,
        id: CategoryId,
        name: impl Into<String>,
        to: CategoryId,
    ) -> bool {
        let Some(category) = self.root.find_mut(to) else {
            return false;
        };
        category.categories.push(Category::new(id, name));
        true
    }

    /// Renames category `id`.
    pub fn rename(&mut self, id: CategoryId, name: impl Into<String>) {
        if let Some(category) = self.root.find_mut(id) {
            category.name = name.into();
        }
    }

    /// The map in `from` is in `to` now; `false` if `to` is in the
    /// collection already or `from` isn't.
    pub fn relocate(&mut self, from: &Path, to: impl Into<PathBuf>) -> bool {
        let to = to.into();
        if self.contains(&to) {
            return false;
        }
        let holds = |c: &Category| c.maps.iter().any(|m| m.file == from);
        let map = self
            .root
            .holder_mut(&holds)
            .and_then(|c| c.maps.iter_mut().find(|m| m.file == from));
        let Some(map) = map else { return false };
        map.file = to;
        true
    }

    /// Takes `entry` out. What a category holds goes to the category it was
    /// in; the outermost one stays.
    pub fn remove(&mut self, entry: &Entry) -> bool {
        let Some(parent) = self.parent_mut(entry) else {
            return false;
        };
        match entry {
            Entry::Map(file) => parent.maps.retain(|m| m.file != *file),
            Entry::Category(id) => {
                let Some(at) = parent.categories.iter().position(|c| c.id == *id) else {
                    return false;
                };
                let removed = parent.categories.remove(at);
                parent.categories.splice(at..at, removed.categories);
                parent.maps.extend(removed.maps);
            }
        }
        true
    }

    /// Moves `entry` into category `to`; `false` if it can't go there (a
    /// category into itself) or is there already.
    pub fn move_to(&mut self, entry: &Entry, to: CategoryId) -> bool {
        let inside_itself = match entry {
            Entry::Category(id) => self.category(*id).is_some_and(|c| c.find(to).is_some()),
            Entry::Map(_) => false,
        };
        if inside_itself
            || self.category(to).is_none()
            || self.parent(entry).is_none_or(|p| p.id == to)
        {
            return false;
        }
        let Some(from) = self.parent_mut(entry) else {
            return false;
        };
        match entry {
            Entry::Map(file) => {
                let Some(at) = from.maps.iter().position(|m| m.file == *file) else {
                    return false;
                };
                let map = from.maps.remove(at);
                if let Some(to) = self.root.find_mut(to) {
                    to.maps.push(map);
                }
            }
            Entry::Category(id) => {
                let Some(at) = from.categories.iter().position(|c| c.id == *id) else {
                    return false;
                };
                let category = from.categories.remove(at);
                if let Some(to) = self.root.find_mut(to) {
                    to.categories.push(category);
                }
            }
        }
        true
    }

    /// Moves `entry` one place up or down among its kind in its category;
    /// `false` if it is the first or last one.
    pub fn step(&mut self, entry: &Entry, up: bool) -> bool {
        let Some(parent) = self.parent_mut(entry) else {
            return false;
        };
        match entry {
            Entry::Map(file) => parent
                .maps
                .iter()
                .position(|m| m.file == *file)
                .is_some_and(|i| step(&mut parent.maps, i, up)),
            Entry::Category(id) => parent
                .categories
                .iter()
                .position(|c| c.id == *id)
                .is_some_and(|i| step(&mut parent.categories, i, up)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOT: CategoryId = CategoryId(1);
    const CITY: CategoryId = CategoryId(2);
    const SEWERS: CategoryId = CategoryId(3);
    const WILDS: CategoryId = CategoryId(4);

    /// Campaign: [City: [Sewers: rats], tavern, gate], [Wilds], prologue.
    fn campaign() -> Collection {
        let mut c = Collection::new(ROOT, "Campaign");
        assert!(c.add_category(CITY, "City", ROOT));
        assert!(c.add_category(SEWERS, "Sewers", CITY));
        assert!(c.add_category(WILDS, "Wilds", ROOT));
        assert!(c.add_map("rats.slothmap", SEWERS));
        assert!(c.add_map("tavern.slothmap", CITY));
        assert!(c.add_map("gate.slothmap", CITY));
        assert!(c.add_map("prologue.slothmap", ROOT));
        c
    }

    fn map(name: &str) -> Entry {
        Entry::Map(format!("{name}.slothmap").into())
    }

    fn maps_of(c: &Collection, id: CategoryId) -> Vec<String> {
        let category = c.category(id).unwrap();
        category.maps.iter().map(MapRef::name).collect()
    }

    fn names(c: &Collection) -> Vec<(usize, String)> {
        c.categories()
            .iter()
            .map(|(d, c)| (*d, c.name.clone()))
            .collect()
    }

    #[test]
    fn a_map_is_in_a_collection_once() {
        let mut c = campaign();
        assert!(!c.add_map("rats.slothmap", WILDS));
        assert!(
            !c.add_map("new.slothmap", CategoryId(9)),
            "no such category"
        );
        assert_eq!(c.maps().len(), 4);
        assert_eq!(c.parent(&map("rats")).unwrap().id, SEWERS);
        assert!(!c.relocate(Path::new("rats.slothmap"), "gate.slothmap"));
        assert!(c.relocate(Path::new("rats.slothmap"), "old/rats.slothmap"));
        assert!(c.contains(Path::new("old/rats.slothmap")));
        assert!(!c.contains(Path::new("rats.slothmap")));
    }

    #[test]
    fn what_a_removed_category_holds_moves_up() {
        let mut c = campaign();
        assert!(c.remove(&Entry::Category(CITY)));
        let left = [(0, "Campaign"), (1, "Sewers"), (1, "Wilds")];
        assert_eq!(names(&c), left.map(|(d, n)| (d, n.to_string())));
        assert_eq!(maps_of(&c, ROOT), ["prologue", "tavern", "gate"]);
        assert!(!c.remove(&Entry::Category(ROOT)), "the collection stays");
        assert!(c.remove(&map("gate")));
        assert!(!c.remove(&map("gate")));
    }

    #[test]
    fn entries_move_between_categories_but_not_into_themselves() {
        let mut c = campaign();
        assert!(c.move_to(&map("tavern"), WILDS));
        assert_eq!(maps_of(&c, WILDS), ["tavern"]);
        assert!(!c.move_to(&map("tavern"), WILDS), "it is there");
        let before = c.clone();
        assert!(!c.move_to(&Entry::Category(CITY), SEWERS));
        assert!(!c.move_to(&Entry::Category(CITY), CITY));
        assert!(!c.move_to(&map("gate"), CategoryId(9)));
        assert_eq!(c, before, "nothing is lost");
        assert!(c.move_to(&Entry::Category(CITY), WILDS));
        assert_eq!(names(&c)[2], (2, "City".to_string()));
        assert_eq!(names(&c)[3], (3, "Sewers".to_string()));
    }

    #[test]
    fn entries_step_up_and_down_to_the_ends() {
        let mut c = campaign();
        assert!(c.step(&map("gate"), true));
        assert_eq!(maps_of(&c, CITY), ["gate", "tavern"]);
        assert!(!c.step(&map("gate"), true));
        assert!(!c.step(&Entry::Category(WILDS), false));
        assert!(c.step(&Entry::Category(CITY), false));
        assert_eq!(names(&c)[1].1, "Wilds");
        assert!(!c.step(&Entry::Category(ROOT), true));
    }
}
