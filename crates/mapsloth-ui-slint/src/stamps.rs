//! The library's Stamps tab: the saved prefabs (ADR-0034) as thumbnails in
//! rows of as many as fit, narrowed by a search for their names; picking
//! one hands it to the tool that stamps prefabs (`Tool::takes_prefabs`).

use std::cell::{Cell, RefCell};

use mapsloth_application::{
    ports::{AssetImages, AssetLookup, PrefabStore},
    prefabs,
};
use mapsloth_domain::scene::Scene;
use slint::{Image, Model, ModelNotify, ModelRc, ModelTracker, VecModel};

use crate::{
    MainWindow, Shared, State, action,
    assets::slint_image,
    generated::{AssetCell, AssetRow},
    hosted, with_state,
};

/// Longer side of a stamp's thumbnail in pixels (the largest tile is 140).
const THUMBNAIL_SIDE: f64 = 192.0;

/// A saved stamp as the tab shows it.
struct Stamp {
    key: String,
    scene: Scene,
    image: Image,
}

/// The stamps in the prefab store, read again on [`StampShelf::refresh`].
pub struct StampShelf {
    store: Box<dyn PrefabStore>,
    /// Every stamp, by name.
    items: RefCell<Vec<Stamp>>,
    /// The words searched for (lower case).
    query: RefCell<Vec<String>>,
    /// Indices into `items` of the stamps the search finds.
    shown: RefCell<Vec<usize>>,
    columns: Cell<usize>,
    notify: ModelNotify,
}

impl StampShelf {
    /// Shows the stamps kept in `store`.
    pub fn new(store: Box<dyn PrefabStore>) -> Self {
        Self {
            store,
            items: RefCell::default(),
            query: RefCell::default(),
            shown: RefCell::default(),
            columns: Cell::new(1),
            notify: ModelNotify::default(),
        }
    }

    /// Stamps per row, as many as fit the tab's width.
    pub fn set_columns(&self, columns: usize) {
        let columns = columns.max(1);
        if self.columns.replace(columns) != columns {
            self.notify.reset();
        }
    }

    /// Every stamp in the store: key and name (read again; the shelf
    /// itself is only read while its tab shows).
    pub fn names(&self) -> Vec<(String, String)> {
        self.store
            .list()
            .unwrap_or_default()
            .into_iter()
            .map(|p| (p.key, p.name))
            .collect()
    }

    /// How many stamps the search finds.
    pub fn count(&self) -> usize {
        self.shown.borrow().len()
    }

    /// How many stamps there are.
    pub fn total(&self) -> usize {
        self.items.borrow().len()
    }

    /// Shows only stamps whose name holds every word of `text` (any
    /// case; empty: all).
    pub fn search(&self, text: &str) {
        *self.query.borrow_mut() = text.split_whitespace().map(str::to_lowercase).collect();
        self.filter();
    }

    fn filter(&self) {
        let query = self.query.borrow();
        *self.shown.borrow_mut() = self
            .items
            .borrow()
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                let name = s.scene.name.to_lowercase();
                query.iter().all(|w| name.contains(w.as_str()))
            })
            .map(|(i, _)| i)
            .collect();
        self.notify.reset();
    }

    /// Reads the store again. Thumbnails are baked only for stamps that
    /// are new or changed. Returns an error to show if the store can't be
    /// read.
    pub fn refresh(&self, assets: &dyn AssetLookup, images: &dyn AssetImages) -> Option<String> {
        let list = match self.store.list() {
            Ok(list) => list,
            Err(e) => return Some(format!("Could not read the stamps: {e}")),
        };
        let mut old = self.items.take();
        let mut items = Vec::with_capacity(list.len());
        for info in list {
            let Ok(scene) = self.store.load(&info.key) else {
                continue;
            };
            let kept = old
                .iter()
                .position(|s| s.key == info.key && s.scene == scene)
                .map(|i| old.swap_remove(i));
            items.push(kept.unwrap_or_else(|| {
                let image = prefabs::preview(&scene, assets, images, THUMBNAIL_SIDE)
                    .map(|p| slint_image(&p.image))
                    .unwrap_or_default();
                Stamp {
                    key: info.key,
                    scene,
                    image,
                }
            }));
        }
        *self.items.borrow_mut() = items;
        self.filter();
        None
    }
}

/// What a stamp holds, under its name: `3 objects · 1 light`.
fn contents(scene: &Scene) -> String {
    let plural = |n: usize, one: &str| {
        if n == 1 {
            format!("1 {one}")
        } else {
            format!("{n} {one}s")
        }
    };
    let mut text = plural(scene.objects.len(), "object");
    if !scene.lights.is_empty() {
        text.push_str(" · ");
        text.push_str(&plural(scene.lights.len(), "light"));
    }
    text
}

impl Model for StampShelf {
    type Data = AssetRow;

    fn row_count(&self) -> usize {
        self.count().div_ceil(self.columns.get())
    }

    fn row_data(&self, row: usize) -> Option<AssetRow> {
        let columns = self.columns.get();
        let items = self.items.borrow();
        let shown = self.shown.borrow();
        let first = row * columns;
        (first < shown.len()).then(|| {
            let cells: Vec<AssetCell> = shown[first..(first + columns).min(shown.len())]
                .iter()
                .map(|&i| &items[i])
                .map(|s| AssetCell {
                    valid: true,
                    hash: s.key.as_str().into(),
                    name: s.scene.name.as_str().into(),
                    image: s.image.clone(),
                    size: contents(&s.scene).into(),
                })
                .collect();
            AssetRow {
                cells: ModelRc::new(VecModel::from(cells)),
            }
        })
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
}

/// Reads the stamps again if the Stamps tab shows (after the Stamp tool
/// saved, renamed or deleted one).
pub fn refresh_if_shown(ui: &MainWindow, s: &mut State) {
    if ui.get_library_tab() == 1 {
        refresh(ui, s);
    }
}

fn refresh(ui: &MainWindow, s: &mut State) {
    if let Some(error) = s
        .stamps
        .refresh(s.assets.as_ref(), s.services.images.as_ref())
    {
        s.status = error;
    }
    show_count(ui, s);
}

fn show_count(ui: &MainWindow, s: &State) {
    let count = |n: usize| i32::try_from(n).unwrap_or(i32::MAX);
    ui.set_stamp_count(count(s.stamps.count()));
    ui.set_stamp_total(count(s.stamps.total()));
}

/// The Stamps tab's callbacks.
pub fn connect(ui: &MainWindow, state: &Shared) {
    ui.set_stamp_rows(ModelRc::from(state.borrow().stamps.clone()));
    ui.on_library_tab_changed(with_state(ui, state, |ui, s, _tab: i32| {
        refresh_if_shown(ui, s);
    }));
    ui.on_search_stamps(with_state(ui, state, |ui, s, text: slint::SharedString| {
        s.stamps.search(&text);
        show_count(ui, s);
    }));
    ui.on_stamp_columns(with_state(ui, state, |_, s, columns: i32| {
        s.stamps.set_columns(usize::try_from(columns).unwrap_or(1));
    }));
    ui.on_pick_stamp(with_state(ui, state, |ui, s, key: slint::SharedString| {
        if !hosted::prefab_picked(ui, s, &key) {
            s.status = "No tool stamps prefabs".into();
        }
    }));
    ui.on_open_stamp_tool(action(ui, state, |ui, s| {
        if hosted::open_prefab_tool(ui, s).is_none() {
            s.status = "No tool stamps prefabs".into();
        }
    }));
}

#[cfg(test)]
mod tests {
    use mapsloth_application::{
        document::new_scene,
        ports::{AssetError, DecodedImage, NoAssets, SequentialIdGenerator},
        testing::MemoryPrefabStore,
    };
    use mapsloth_domain::{
        geometry::{Point, Transform},
        id::{LayerId, ObjectId},
        scene::{ContentHash, PlacedObject},
    };

    use super::*;

    /// Every asset is a grey square.
    struct Grey;

    impl AssetImages for Grey {
        fn decode(&self, _: &ContentHash, _: u32) -> Result<DecodedImage, AssetError> {
            Ok(DecodedImage {
                width: 4,
                height: 4,
                rgba: vec![128; 64],
            })
        }
    }

    fn prefab(ids: &mut SequentialIdGenerator, name: &str, objects: u64) -> Scene {
        let mut scene = new_scene(ids);
        scene.name = name.into();
        let asset = ContentHash::parse(&format!("sha256-{}", "a".repeat(64))).unwrap();
        for i in 0..objects {
            let x = f64::from(u32::try_from(i).unwrap());
            scene.objects.push(PlacedObject {
                id: ObjectId(100 + u128::from(i)),
                layer: LayerId(1),
                asset: asset.clone(),
                transform: Transform::at(Point::new(x, 0.0)),
                appearance: Default::default(),
                clip: None,
                opaque: Default::default(),
            });
        }
        scene
    }

    fn names(shelf: &StampShelf) -> Vec<(String, String)> {
        (0..shelf.row_count())
            .flat_map(|r| {
                let row = shelf.row_data(r).unwrap();
                row.cells
                    .iter()
                    .map(|c| (c.name.to_string(), c.size.to_string()))
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    #[test]
    fn the_shelf_follows_the_store_in_rows_that_fit() {
        let store = MemoryPrefabStore::default();
        let mut ids = SequentialIdGenerator::default();
        let barrels = prefab(&mut ids, "Barrels", 3);
        store.save(&barrels).unwrap();
        store.save(&prefab(&mut ids, "Altar", 1)).unwrap();
        let shelf = StampShelf::new(Box::new(store.clone()));
        assert_eq!(shelf.refresh(&NoAssets, &Grey), None);
        assert_eq!(
            names(&shelf),
            [
                ("Altar".to_string(), "1 object".to_string()),
                ("Barrels".to_string(), "3 objects".to_string())
            ]
        );
        assert_eq!(shelf.row_count(), 2, "one per row until the width is known");
        shelf.set_columns(5);
        assert_eq!(shelf.row_count(), 1);
        // Renamed and deleted elsewhere (the Stamp tool).
        let mut renamed = barrels;
        renamed.name = "Barrel stack".into();
        store.save(&renamed).unwrap();
        let altar = store.list().unwrap()[0].key.clone();
        store.remove(&altar).unwrap();
        shelf.refresh(&NoAssets, &Grey);
        assert_eq!(
            names(&shelf),
            [("Barrel stack".to_string(), "3 objects".to_string())]
        );
    }

    #[test]
    fn the_search_finds_stamps_by_every_word_of_their_name() {
        let store = MemoryPrefabStore::default();
        let mut ids = SequentialIdGenerator::default();
        for name in ["Barrel stack", "Altar", "Broken barrels"] {
            store.save(&prefab(&mut ids, name, 1)).unwrap();
        }
        let shelf = StampShelf::new(Box::new(store.clone()));
        shelf.refresh(&NoAssets, &Grey);
        shelf.search("BARREL");
        let found = |shelf: &StampShelf| -> Vec<String> {
            names(shelf).into_iter().map(|(n, _)| n).collect()
        };
        assert_eq!(found(&shelf), ["Barrel stack", "Broken barrels"]);
        shelf.search("barrel  broken");
        assert_eq!(found(&shelf), ["Broken barrels"]);
        assert_eq!((shelf.count(), shelf.total()), (1, 3));
        // Kept when the store is read again.
        store
            .save(&prefab(&mut ids, "Barrel heap broken", 1))
            .unwrap();
        shelf.refresh(&NoAssets, &Grey);
        assert_eq!(found(&shelf), ["Barrel heap broken", "Broken barrels"]);
        shelf.search("");
        assert_eq!(shelf.count(), 4);
    }
}
