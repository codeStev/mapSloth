//! The pack builder's dialog (ADR-0131): the session keeps the pack
//! (ADR-0098); this shows it and sends intents.

use std::{cell::RefCell, sync::Arc};

use mapsloth_session::{Intent, PackEdit, PackForm, PackFormat, PackView, plugin_api::Picture};
use slint::{ComponentHandle, Image, ModelRc, SharedString, VecModel};

use crate::{
    MainWindow, Shared, State, action,
    assets::slint_image,
    generated::{PackRow, PackState, PackTagSet},
    intents::send,
    with_state,
};

/// The pack as last shown, and the picked image.
#[derive(Default)]
pub struct Pack {
    view: RefCell<Option<PackView>>,
    picture: RefCell<Option<Picture>>,
}

/// Pushes the session's pack into the dialog where it changed.
pub fn show(ui: &MainWindow, s: &State) {
    show_picture(ui, s);
    let Some(view) = s.session.pack_view() else {
        return;
    };
    if s.pack.view.borrow().as_ref() == Some(view) {
        return;
    }
    let p = ui.global::<PackState>();
    let int = |n: usize| i32::try_from(n).unwrap_or(-1);
    let form = &view.form;
    p.set_name(form.name.as_str().into());
    p.set_version(form.version.as_str().into());
    p.set_author(form.author.as_str().into());
    p.set_license(form.license.as_str().into());
    p.set_license_url(form.license_url.as_str().into());
    p.set_commercial_maps(form.commercial_maps);
    p.set_vtt_export_baked(form.vtt_export_baked);
    p.set_embed_in_shared_files(form.embed_in_shared_files);
    p.set_redistribution(form.redistribution);
    let old = s.pack.view.take();
    let old = old.as_ref();
    // Filled again, a list starts at its top.
    if old.is_none_or(|old| old.rows != view.rows) {
        show_rows(&p, view);
    }
    if old.is_none_or(|old| old.tag_sets != view.tag_sets) {
        let sets: Vec<PackTagSet> = view
            .tag_sets
            .iter()
            .map(|set| PackTagSet {
                name: set.name.as_str().into(),
                tags: set.tags.as_str().into(),
            })
            .collect();
        p.set_tag_sets(ModelRc::new(VecModel::from(sets)));
    }
    if old.is_none() {
        let categories: Vec<SharedString> = view.categories.iter().map(Into::into).collect();
        p.set_categories(ModelRc::new(VecModel::from(categories)));
    }
    let picked = view.picked.as_ref();
    p.set_picked(picked.map_or(0, |v| int(v.count)));
    p.set_category(picked.and_then(|v| v.category).map_or(-1, int));
    let name = picked.and_then(|v| v.name.as_deref()).unwrap_or_default();
    let tags = picked.map_or("", |v| &v.tags);
    p.set_known_name(name.into());
    p.set_picked_name(name.into());
    p.set_known_tags(tags.into());
    p.set_picked_tags(tags.into());
    p.set_colorable(picked.is_some_and(|v| v.colorable));
    p.set_wall_mounted(picked.is_some_and(|v| v.wall_mounted));
    p.set_note(view.note.as_str().into());
    p.set_share(view.share.unwrap_or(-1.0));
    p.set_busy(view.busy);
    p.set_unsaved(view.unsaved);
    let shown = view.clone();
    s.pack.view.replace(Some(shown));
}

/// The rows, changed in place where there are as many as before.
fn show_rows(p: &PackState, view: &PackView) {
    use slint::Model;
    let rows: Vec<PackRow> = view
        .rows
        .iter()
        .map(|r| PackRow {
            name: r.name.as_str().into(),
            meta: r.meta.as_str().into(),
            picked: r.picked,
        })
        .collect();
    let shown = p.get_rows();
    if shown.row_count() != rows.len() {
        p.set_rows(ModelRc::new(VecModel::from(rows)));
        return;
    }
    for (i, row) in rows.into_iter().enumerate() {
        if shown.row_data(i).as_ref() != Some(&row) {
            shown.set_row_data(i, row);
        }
    }
}

fn show_picture(ui: &MainWindow, s: &State) {
    let picture = s.session.pack_picture();
    let same = match (s.pack.picture.borrow().as_ref(), picture) {
        (Some(a), Some(b)) => Arc::ptr_eq(&a.0, &b.0),
        (None, None) => true,
        _ => false,
    };
    if !same {
        let image = picture.map_or_else(Image::default, |p| slint_image(&p.0));
        ui.global::<PackState>().set_picture(image);
        s.pack.picture.replace(picture.cloned());
    }
}

fn form(ui: &MainWindow) -> PackForm {
    let p = ui.global::<PackState>();
    PackForm {
        name: p.get_name().into(),
        version: p.get_version().into(),
        author: p.get_author().into(),
        license: p.get_license().into(),
        license_url: p.get_license_url().into(),
        commercial_maps: p.get_commercial_maps(),
        vtt_export_baked: p.get_vtt_export_baked(),
        embed_in_shared_files: p.get_embed_in_shared_files(),
        redistribution: p.get_redistribution(),
    }
}

/// Changes the picked images; the fields show what came of it.
fn edit(ui: &MainWindow, s: &mut State, edit: PackEdit) {
    send(ui, s, Intent::EditPackImages(edit));
    s.pack.view.replace(None);
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    let p = ui.global::<PackState>();
    p.on_opened(action(ui, state, |ui, s| {
        send(ui, s, Intent::OpenPackBuilder);
    }));
    p.on_new(action(ui, state, |ui, s| {
        send(ui, s, Intent::NewPack);
    }));
    p.on_open_file(action(ui, state, |ui, s| {
        send(ui, s, Intent::OpenPack);
    }));
    p.on_add_images(action(ui, state, |ui, s| {
        send(ui, s, Intent::AddPackImages);
    }));
    p.on_add_folder(action(ui, state, |ui, s| {
        send(ui, s, Intent::AddPackFolder);
    }));
    p.on_form_edited(action(ui, state, |ui, s| {
        send(ui, s, Intent::SetPackForm(form(ui)));
    }));
    let save = |ui: &MainWindow, s: &mut State, format| {
        let import = ui.global::<PackState>().get_import();
        send(ui, s, Intent::SavePack { format, import });
    };
    p.on_save(action(ui, state, move |ui, s| {
        save(ui, s, PackFormat::Sloth)
    }));
    p.on_save_dungeondraft(action(ui, state, move |ui, s| {
        save(ui, s, PackFormat::Dungeondraft);
    }));
    connect_images(ui, state);
}

/// Picking images and changing them.
fn connect_images(ui: &MainWindow, state: &Shared) {
    let p = ui.global::<PackState>();
    let pick = with_state(ui, state, |ui, s, (row, more): (i32, bool)| {
        if let Ok(row) = usize::try_from(row) {
            send(ui, s, Intent::PickPackImage { row, more });
        }
    });
    p.on_pick(move |row, more| pick((row, more)));
    p.on_pick_all(with_state(ui, state, |ui, s, all: bool| {
        send(ui, s, Intent::PickPackImages(all));
    }));
    p.on_rename(with_state(ui, state, |ui, s, name: SharedString| {
        edit(ui, s, PackEdit::Name(name.into()));
    }));
    p.on_set_tags(with_state(ui, state, |ui, s, tags: SharedString| {
        edit(ui, s, PackEdit::Tags(tags.into()));
    }));
    p.on_set_category(with_state(ui, state, |ui, s, category: i32| {
        if let Ok(category) = usize::try_from(category) {
            edit(ui, s, PackEdit::Category(category));
        }
    }));
    p.on_set_colorable(with_state(ui, state, |ui, s, on: bool| {
        edit(ui, s, PackEdit::Colorable(on));
    }));
    p.on_set_wall_mounted(with_state(ui, state, |ui, s, on: bool| {
        edit(ui, s, PackEdit::WallMounted(on));
    }));
    p.on_remove(action(ui, state, |ui, s| {
        edit(ui, s, PackEdit::Remove);
    }));
    let set_tag_set = with_state(
        ui,
        state,
        |ui, s, (name, tags): (SharedString, SharedString)| {
            let (name, tags) = (name.into(), tags.into());
            send(ui, s, Intent::SetPackTagSet { name, tags });
        },
    );
    p.on_set_tag_set(move |name, tags| set_tag_set((name, tags)));
}
