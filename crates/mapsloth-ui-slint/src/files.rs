//! New, open and save, with native dialogs (ADR-0022).

use std::path::Path;

use mapsloth_application::document::{Document, SaveError, new_scene_of};
use mapsloth_domain::geometry::Point;
use mapsloth_plugin_api::Importer;
use rfd::{FileDialog, MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use slint::{CloseRequestResponse, ComponentHandle};

use crate::{MainWindow, Shared, State, action, autosave, settings, with_state};

const FILE_FILTER: (&str, &[&str]) = ("MapSloth map", &["slothmap"]);

pub fn error_dialog(title: &str, message: &str) {
    MessageDialog::new()
        .set_level(MessageLevel::Error)
        .set_title(title)
        .set_description(message)
        .show();
}

/// Asks to save unsaved changes and drops the autosave copy unless the
/// user cancelled. Returns `false` if the user cancelled.
pub fn confirm_discard(state: &mut State) -> bool {
    let go_on = ask_to_save(state);
    if go_on {
        // Saved, deliberately discarded or never changed: no copy needed.
        autosave::discard(state);
    }
    go_on
}

/// Asks to save unsaved changes. Returns `false` if the user cancelled.
fn ask_to_save(state: &mut State) -> bool {
    if !state.document.is_dirty() {
        return true;
    }
    let answer = MessageDialog::new()
        .set_level(MessageLevel::Warning)
        .set_title("Unsaved changes")
        .set_description(format!(
            "Save changes to “{}” first?",
            state.document.title().trim_end_matches(" *")
        ))
        .set_buttons(MessageButtons::YesNoCancel)
        .show();
    match answer {
        MessageDialogResult::Yes => save(state, false),
        MessageDialogResult::No => true,
        _ => false,
    }
}

/// Saves the document, asking for a path if needed. Returns `true` on success.
fn save(state: &mut State, ask_path: bool) -> bool {
    let State {
        services,
        document,
        status,
        ..
    } = state;
    let repo = services.repository.as_ref();
    let result = match (ask_path, document.path().is_some()) {
        (false, true) => document.save(repo).map_err(|e| match e {
            SaveError::Repository(e) => e.to_string(),
            SaveError::NoPath => "no file name".into(),
        }),
        _ => {
            let name = format!("{}.slothmap", document.title().trim_end_matches(" *"));
            let Some(mut path) = FileDialog::new()
                .add_filter(FILE_FILTER.0, FILE_FILTER.1)
                .set_file_name(name)
                .save_file()
            else {
                return false;
            };
            if path.extension().is_none() {
                path.set_extension("slothmap");
            }
            document.save_as(repo, &path).map_err(|e| e.to_string())
        }
    };
    match result {
        Ok(()) => {
            *status = format!(
                "Saved to {}",
                document
                    .path()
                    .map(Path::display)
                    .map(|d| d.to_string())
                    .unwrap_or_default()
            );
            true
        }
        Err(e) => {
            error_dialog("Could not save map", &e);
            false
        }
    }
}

/// Opens a map from another tool as a new, unsaved map; what couldn't be
/// taken over goes to the status bar.
fn import_map(s: &mut State, importer: &dyn Importer, path: &Path) {
    let State {
        services, assets, ..
    } = s;
    let library = assets.library.borrow();
    let result = importer.import(path, services.ids.as_mut(), library.as_ref());
    drop(library);
    match result {
        Ok(imported) => {
            s.set_document(Document::recovered(imported.scene, None));
            let notes = if imported.warnings.is_empty() {
                String::new()
            } else {
                format!(" – {}", imported.warnings.join("; "))
            };
            s.status = format!("Imported {}{notes}", path.display());
        }
        Err(e) => error_dialog("Could not import map", &format!("{}: {e}", path.display())),
    }
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    let new_map = with_state(ui, state, |_, s, (width, height): (i32, i32)| {
        if confirm_discard(s) {
            let size = Point::new(f64::from(width.max(1)), f64::from(height.max(1)));
            let scene = new_scene_of(s.services.ids.as_mut(), size);
            s.set_document(Document::new(scene));
            s.status = format!("New map, {width} × {height} cells");
        }
    });
    ui.on_new_map(move |width, height| new_map((width, height)));
    ui.on_open_map(action(ui, state, |_, s| {
        if !confirm_discard(s) {
            return;
        }
        let mut dialog = FileDialog::new().add_filter(FILE_FILTER.0, FILE_FILTER.1);
        for importer in &s.services.importers {
            dialog = dialog.add_filter(importer.name(), &[importer.extension()]);
        }
        let Some(path) = dialog.pick_file() else {
            return;
        };
        let extension = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_lowercase);
        let importer = s
            .services
            .importers
            .iter()
            .find(|i| extension.as_deref() == Some(i.extension()))
            .cloned();
        if let Some(importer) = importer {
            import_map(s, importer.as_ref(), &path);
            return;
        }
        match Document::open(s.services.repository.as_ref(), &path) {
            Ok(doc) => {
                s.set_document(doc);
                s.status = format!("Opened {}", path.display());
            }
            Err(e) => error_dialog("Could not open map", &format!("{}: {e}", path.display())),
        }
    }));
    ui.on_save_map(action(ui, state, |_, s| {
        save(s, false);
    }));
    ui.on_save_map_as(action(ui, state, |_, s| {
        save(s, true);
    }));

    let (state, weak) = (state.clone(), ui.as_weak());
    ui.window().on_close_requested(move || {
        let mut s = state.borrow_mut();
        if confirm_discard(&mut s) {
            if let Some(ui) = weak.upgrade() {
                settings::save(&ui, &mut s);
            }
            CloseRequestResponse::HideWindow
        } else {
            CloseRequestResponse::KeepWindowShown
        }
    });
}
