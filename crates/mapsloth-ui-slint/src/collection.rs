//! The map collection in the right dock (ADR-0119): the session keeps it
//! (ADR-0098); this shows its rows and sends intents.

use std::cell::RefCell;

use mapsloth_session::{CollectionView, Intent, domain::geometry::Point};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{
    MainWindow, Shared, State, action,
    export::{image_format, resolution},
    generated::{CollectionRow, CollectionState},
    intents::send,
    with_state,
};

/// The collection as last shown.
#[derive(Default)]
pub struct Collection(RefCell<Option<CollectionView>>);

/// Pushes the session's collection into the window when it changed.
pub fn show(ui: &MainWindow, s: &State) {
    let view = s.session.collection_view();
    if *s.collection.0.borrow() == view {
        return;
    }
    let c = ui.global::<CollectionState>();
    c.set_open(view.is_some());
    if let Some(view) = &view {
        let int = |n: usize| i32::try_from(n).unwrap_or(0);
        let rows: Vec<CollectionRow> = view
            .rows
            .iter()
            .map(|r| CollectionRow {
                name: r.name.as_str().into(),
                meta: r.meta.as_str().into(),
                depth: i32::try_from(r.depth).unwrap_or(0),
                category: r.category,
                folded: r.folded,
                current: r.current,
                picked: r.picked,
                missing: r.missing,
            })
            .collect();
        c.set_rows(ModelRc::new(VecModel::from(rows)));
        c.set_picked(view.picked.as_str().into());
        c.set_category_picked(view.category_picked);
        c.set_movable(view.movable);
        c.set_missing(view.missing);
        let categories: Vec<SharedString> = view.categories.iter().map(Into::into).collect();
        c.set_categories(ModelRc::new(VecModel::from(categories)));
        c.set_parent(int(view.parent));
        c.set_unsaved(int(view.unsaved));
    }
    s.collection.0.replace(view);
}

/// Shows the collection again from the session, whatever was typed or
/// chosen in the panel (a change that was refused).
fn send_and_show(ui: &MainWindow, s: &mut State, intent: Intent) {
    send(ui, s, intent);
    s.collection.0.replace(None);
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    let c = ui.global::<CollectionState>();
    c.on_new(action(ui, state, |ui, s| {
        send(ui, s, Intent::NewCollection);
    }));
    c.on_open_file(action(ui, state, |ui, s| {
        send(ui, s, Intent::OpenCollection);
    }));
    c.on_close(action(ui, state, |ui, s| {
        send(ui, s, Intent::CloseCollection);
    }));
    c.on_save_all(action(ui, state, |ui, s| {
        send(ui, s, Intent::SaveAllMaps);
    }));
    c.on_pack(action(ui, state, |ui, s| {
        send(ui, s, Intent::PackCollection);
    }));
    c.on_package(action(ui, state, |ui, s| {
        let (images, ppc) = (image_format(ui), resolution(ui));
        send(ui, s, Intent::PackageCollection { images, ppc });
    }));
    c.on_pick(with_state(ui, state, |ui, s, row: i32| {
        if let Ok(row) = usize::try_from(row) {
            send(ui, s, Intent::PickCollectionRow(row));
        }
    }));
    c.on_fold(with_state(ui, state, |ui, s, row: i32| {
        if let Ok(row) = usize::try_from(row) {
            send(ui, s, Intent::FoldCollectionRow(row));
        }
    }));
    let new_map = with_state(
        ui,
        state,
        |ui, s, (name, width, height): (SharedString, i32, i32)| {
            let intent = Intent::NewMapInCollection {
                name: name.into(),
                size: Point::new(f64::from(width.max(1)), f64::from(height.max(1))),
            };
            send(ui, s, intent);
        },
    );
    c.on_new_map(move |name, width, height| new_map((name, width, height)));
    connect_changes(ui, state);
}

/// Adding to the collection and changing the picked entry.
fn connect_changes(ui: &MainWindow, state: &Shared) {
    let c = ui.global::<CollectionState>();
    c.on_add_maps(action(ui, state, |ui, s| {
        send(ui, s, Intent::AddMapsToCollection);
    }));
    c.on_add_open(action(ui, state, |ui, s| {
        send(ui, s, Intent::AddOpenMapToCollection);
    }));
    c.on_add_category(with_state(ui, state, |ui, s, name: SharedString| {
        send(ui, s, Intent::AddCollectionCategory(name.into()));
    }));
    c.on_rename(with_state(ui, state, |ui, s, name: SharedString| {
        send_and_show(ui, s, Intent::RenameCollectionCategory(name.into()));
    }));
    c.on_move_to(with_state(ui, state, |ui, s, category: i32| {
        if let Ok(category) = usize::try_from(category) {
            send_and_show(ui, s, Intent::MoveInCollection(category));
        }
    }));
    c.on_step(with_state(ui, state, |ui, s, steps: i32| {
        send(ui, s, Intent::StepInCollection(steps));
    }));
    c.on_remove(action(ui, state, |ui, s| {
        send(ui, s, Intent::RemoveFromCollection);
    }));
    c.on_locate(action(ui, state, |ui, s| {
        send(ui, s, Intent::LocateCollectionMap);
    }));
}
