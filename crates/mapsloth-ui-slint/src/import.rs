//! The asset browser: search, picking assets for the Place tool, imports on
//! a background thread, and refreshing when decoded images arrive.

use std::path::PathBuf;

use mapsloth_domain::scene::ContentHash;
use rfd::{FileDialog, MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use slint::ComponentHandle;

use crate::{MainWindow, Shared, State, action, hosted, with_state};

/// Packs whose author asks other mapping software not to read them get
/// one confirmation listing them all; the import is never refused
/// (ADR-0031). Returns `false` if the user cancelled.
fn confirm_restricted(s: &State, paths: &[PathBuf]) -> bool {
    let library = s.assets.library.borrow();
    let names: Vec<String> = paths
        .iter()
        .filter_map(|p| library.denies_third_party(p).ok().flatten())
        .collect();
    if names.is_empty() {
        return true;
    }
    let list = names
        .iter()
        .map(|n| format!("• {n}"))
        .collect::<Vec<_>>()
        .join("\n");
    MessageDialog::new()
        .set_level(MessageLevel::Info)
        .set_title("Packs asking not to be read")
        .set_description(format!(
            "The authors of these packs ask other mapping software not to read them:\n\n{list}\n\nImport them anyway for your own use?"
        ))
        .set_buttons(MessageButtons::OkCancelCustom(
            "Import anyway".into(),
            "Cancel".into(),
        ))
        .show()
        == MessageDialogResult::Custom("Import anyway".into())
}

/// Imports `paths` one after another on a background thread, reporting
/// progress in the status bar.
fn start_import(ui: &MainWindow, s: &mut State, paths: Vec<PathBuf>) {
    if paths.is_empty() || s.importing {
        return;
    }
    if !confirm_restricted(s, &paths) {
        s.status = "Import cancelled".into();
        return;
    }
    s.importing = true;
    s.status = format!(
        "Importing {} source{}…",
        paths.len(),
        if paths.len() == 1 { "" } else { "s" }
    );
    let open_library = s.services.open_library.clone();
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let status = |text: String| {
            let _ = weak.upgrade_in_event_loop(move |ui| ui.set_status(text.into()));
        };
        let summary = match open_library() {
            Err(e) => format!("Could not open the asset library: {e}"),
            Ok(mut library) => {
                let (mut imported, mut new_assets, mut errors) = (0, 0, Vec::new());
                for (i, path) in paths.iter().enumerate() {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let mut progress = |done: usize, total: usize| {
                        status(format!(
                            "Importing {name} ({}/{}): {done} of {total} assets",
                            i + 1,
                            paths.len()
                        ));
                    };
                    match library.import(path, &mut progress) {
                        Ok(report) => {
                            imported += 1;
                            new_assets += report.new_assets;
                        }
                        Err(e) => errors.push(format!("{name}: {e}")),
                    }
                }
                let mut text = format!(
                    "Imported {imported} source{}, {new_assets} new assets",
                    if imported == 1 { "" } else { "s" }
                );
                if !errors.is_empty() {
                    text += &format!(" – {} failed: {}", errors.len(), errors.join("; "));
                }
                text
            }
        };
        let _ = weak.upgrade_in_event_loop(move |ui| ui.invoke_import_finished(summary.into()));
    });
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    ui.on_import_packs(action(ui, state, |ui, s| {
        let paths = FileDialog::new()
            .set_title("Import Dungeondraft packs")
            .add_filter("Dungeondraft pack", &["dungeondraft_pack"])
            .pick_files()
            .unwrap_or_default();
        start_import(ui, s, paths);
    }));

    ui.on_import_folder(action(ui, state, |ui, s| {
        let Some(folder) = FileDialog::new()
            .set_title("Import a folder of images")
            .pick_folder()
        else {
            return;
        };
        start_import(ui, s, vec![folder]);
    }));

    ui.on_import_finished(with_state(
        ui,
        state,
        |_, s, summary: slint::SharedString| {
            s.importing = false;
            s.assets.forget_sizes();
            s.grid.refresh();
            s.status = summary.into();
        },
    ));

    // The library's width changed: as many assets per row as fit.
    ui.on_asset_columns(with_state(ui, state, |_, s, columns: i32| {
        s.grid.set_columns(usize::try_from(columns).unwrap_or(1));
    }));
    ui.on_library_for_tool_toggled(with_state(ui, state, |_, s, on: bool| {
        s.grid.set_for_tool(on);
    }));
    ui.on_library_recent_toggled(with_state(ui, state, |_, s, on: bool| {
        s.grid.set_show_recent(on);
    }));
    ui.on_search_assets(with_state(ui, state, |_, s, text: slint::SharedString| {
        s.grid.search(&text);
    }));

    ui.on_pick_asset(with_state(ui, state, |ui, s, hash: slint::SharedString| {
        let Some(hash) = ContentHash::parse(&hash) else {
            return;
        };
        let name = s.grid.summary(&hash).map(|a| a.name).unwrap_or_default();
        s.selected_asset = Some(hash.clone());
        s.grid.used(&hash);
        // Tools that work with assets keep going with the picked one; the
        // others switch to Place.
        s.status = format!("Picked “{name}” – it's used by this tool's options");
        if !hosted::asset_picked(ui, s, &hash) {
            ui.set_tool(hosted::PLACE.into());
            s.status = format!("Placing “{name}”: click on the map (Esc or Select (1) to stop)");
        }
    }));

    ui.on_search_ready(action(ui, state, |ui, s| {
        if s.grid.results_arrived() {
            ui.set_asset_scroll(0.0);
        }
    }));

    ui.on_images_ready(action(ui, state, |_, s| {
        s.assets.images.borrow_mut().poll();
        s.grid.thumbnails_arrived();
    }));
}
