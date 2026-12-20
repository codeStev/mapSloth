//! The asset browser: search, picking assets for the Place tool, importing
//! packs (the session runs it, ADR-0098), and refreshing when decoded
//! images arrive.

use mapsloth_session::Intent;
use mapsloth_session::domain::scene::ContentHash;

use crate::{MainWindow, Shared, action, intents::send, with_state};

pub fn connect(ui: &MainWindow, state: &Shared) {
    ui.on_import_packs(action(ui, state, |ui, s| {
        send(ui, s, Intent::ImportPacks);
    }));
    ui.on_import_folder(action(ui, state, |ui, s| {
        send(ui, s, Intent::ImportFolder);
    }));

    // The library's width changed: as many assets per row as fit.
    ui.on_asset_columns(with_state(ui, state, |_, s, columns: i32| {
        s.grid.set_columns(usize::try_from(columns).unwrap_or(1));
    }));
    ui.on_library_for_tool_toggled(with_state(ui, state, |ui, s, on: bool| {
        send(ui, s, Intent::LibraryForTool(on));
    }));
    ui.on_library_recent_toggled(with_state(ui, state, |ui, s, on: bool| {
        send(ui, s, Intent::LibraryRecent(on));
    }));
    ui.on_search_assets(with_state(ui, state, |ui, s, text: slint::SharedString| {
        send(ui, s, Intent::SearchAssets(text.into()));
    }));

    ui.on_pick_asset(with_state(ui, state, |ui, s, hash: slint::SharedString| {
        if let Some(hash) = ContentHash::parse(&hash) {
            send(ui, s, Intent::PickAsset(hash));
        }
    }));

    ui.on_search_ready(action(ui, state, |ui, s| {
        if let Some((generation, items)) = s.grid.take_results() {
            send(ui, s, Intent::AssetsFound { generation, items });
        }
    }));

    ui.on_images_ready(action(ui, state, |_, s| {
        s.assets.images.borrow_mut().poll();
        s.grid.thumbnails_arrived();
    }));
}
