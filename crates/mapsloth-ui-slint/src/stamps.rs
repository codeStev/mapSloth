//! The library's Stamps tab: the session's stamps (ADR-0034, ADR-0098) as
//! thumbnails in rows of as many as fit. Picking one hands it to the tool
//! that stamps prefabs (`Tool::takes_prefabs`).

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
};

use mapsloth_application::{
    ports::{AssetImages, AssetLookup},
    prefabs,
};
use mapsloth_domain::scene::Scene;
use mapsloth_session::{Intent, Stamp};
use slint::{Image, Model, ModelNotify, ModelRc, ModelTracker, VecModel};

use crate::{
    MainWindow, Shared, State, action,
    assets::slint_image,
    generated::{AssetCell, AssetRow},
    hosted,
    intents::send,
    with_state,
};

/// Longer side of a stamp's thumbnail in pixels (the largest tile is 140).
const THUMBNAIL_SIDE: f64 = 192.0;

/// The Stamps tab's grid: the session's stamps with their thumbnails.
#[derive(Default)]
pub struct StampShelf {
    /// The stamps shown: key, name, contents and thumbnail.
    cells: RefCell<Vec<AssetCell>>,
    /// Thumbnails baked so far, by key, with the stamp they show.
    thumbnails: RefCell<HashMap<String, (Scene, Image)>>,
    /// The session's stamps revision shown.
    shown: Cell<Option<u64>>,
    columns: Cell<usize>,
    notify: ModelNotify,
}

impl StampShelf {
    /// Stamps per row, as many as fit the tab's width.
    pub fn set_columns(&self, columns: usize) {
        let columns = columns.max(1);
        if self.columns.replace(columns) != columns {
            self.notify.reset();
        }
    }

    /// Shows the session's stamps `revision`; thumbnails are baked only
    /// for stamps that are new or changed.
    fn show(
        &self,
        revision: u64,
        stamps: &[&Stamp],
        assets: &dyn AssetLookup,
        images: &dyn AssetImages,
    ) {
        if self.shown.replace(Some(revision)) == Some(revision) {
            return;
        }
        let mut thumbnails = self.thumbnails.borrow_mut();
        *self.cells.borrow_mut() = stamps
            .iter()
            .map(|stamp| {
                let fresh = thumbnails
                    .get(&stamp.key)
                    .filter(|(scene, _)| *scene == stamp.scene)
                    .map(|(_, image)| image.clone());
                let image = fresh.unwrap_or_else(|| {
                    let image = prefabs::preview(&stamp.scene, assets, images, THUMBNAIL_SIDE)
                        .map(|p| slint_image(&p.image))
                        .unwrap_or_default();
                    thumbnails.insert(stamp.key.clone(), (stamp.scene.clone(), image.clone()));
                    image
                });
                AssetCell {
                    valid: true,
                    hash: stamp.key.as_str().into(),
                    name: stamp.name.as_str().into(),
                    image,
                    size: stamp.contents.as_str().into(),
                }
            })
            .collect();
        self.notify.reset();
    }
}

impl Model for StampShelf {
    type Data = AssetRow;

    fn row_count(&self) -> usize {
        self.cells
            .borrow()
            .len()
            .div_ceil(self.columns.get().max(1))
    }

    fn row_data(&self, row: usize) -> Option<AssetRow> {
        let columns = self.columns.get().max(1);
        let cells = self.cells.borrow();
        let first = row * columns;
        (first < cells.len()).then(|| AssetRow {
            cells: ModelRc::new(VecModel::from(
                cells[first..(first + columns).min(cells.len())].to_vec(),
            )),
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
        send(ui, s, Intent::RefreshStamps);
    }
}

/// Shows the session's stamps and how many the search finds.
pub fn show(ui: &MainWindow, s: &State) {
    s.stamps.show(
        s.session.stamps_revision(),
        &s.session.stamps_shown(),
        s.assets.as_ref(),
        s.services.images.as_ref(),
    );
    let count = |n: usize| i32::try_from(n).unwrap_or(i32::MAX);
    ui.set_stamp_count(count(s.session.stamps_shown().len()));
    ui.set_stamp_total(count(s.session.stamp_total()));
}

/// The Stamps tab's callbacks.
pub fn connect(ui: &MainWindow, state: &Shared) {
    ui.set_stamp_rows(ModelRc::from(state.borrow().stamps.clone()));
    ui.on_library_tab_changed(with_state(ui, state, |ui, s, _tab: i32| {
        refresh_if_shown(ui, s);
    }));
    ui.on_search_stamps(with_state(ui, state, |ui, s, text: slint::SharedString| {
        send(ui, s, Intent::SearchStamps(text.into()));
    }));
    ui.on_stamp_columns(with_state(ui, state, |_, s, columns: i32| {
        s.stamps.set_columns(usize::try_from(columns).unwrap_or(1));
    }));
    ui.on_pick_stamp(with_state(ui, state, |ui, s, key: slint::SharedString| {
        hosted::prefab_picked(ui, s, &key);
    }));
    ui.on_open_stamp_tool(action(ui, state, |ui, s| {
        hosted::open_prefab_tool(ui, s);
    }));
}
