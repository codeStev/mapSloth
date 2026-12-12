//! New, open and save, with native dialogs (ADR-0022).

use std::path::{Path, PathBuf};

use mapsloth_application::document::{Document, SaveError, new_scene_of};
use mapsloth_domain::geometry::Point;
use mapsloth_plugin_api::{DocumentError, Importer};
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
/// Asks before cells are removed that would leave `what` (e.g. "4 objects
/// and 1 wall") outside the map. Nothing is deleted: they stay in the file
/// and come back if the map grows again; painted terrain there is cut off
/// (Undo brings it back).
pub fn confirm_outside(what: &str) -> bool {
    MessageDialog::new()
        .set_level(MessageLevel::Warning)
        .set_title("Remove cells?")
        .set_description(format!(
            "This leaves {what} outside the map. They stay in the map file and come back when the map grows again; terrain painted there is cut off (Undo brings it back).\n\nRemove the cells?"
        ))
        .set_buttons(MessageButtons::YesNo)
        .show()
        == MessageDialogResult::Yes
}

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

/// Saves the document, to `path` if given; returns where it was saved.
pub fn save_to(state: &mut State, path: Option<&Path>) -> Result<PathBuf, DocumentError> {
    let State {
        services,
        document,
        status,
        ..
    } = state;
    let repo = services.repository.as_ref();
    match path {
        Some(path) => document
            .save_as(repo, path)
            .map_err(|error| DocumentError::File {
                path: path.to_path_buf(),
                error,
            })?,
        None => document.save(repo).map_err(|e| match e {
            SaveError::Repository(error) => DocumentError::File {
                path: document.path().map(Path::to_path_buf).unwrap_or_default(),
                error,
            },
            SaveError::NoPath => DocumentError::NoPath,
        })?,
    }
    let saved = document.path().map(Path::to_path_buf).unwrap_or_default();
    *status = format!("Saved to {}", saved.display());
    Ok(saved)
}

/// Saves the document, asking for a path if needed. Returns `true` on success.
fn save(state: &mut State, ask_path: bool) -> bool {
    let path = if ask_path || state.document.path().is_none() {
        let name = format!("{}.slothmap", state.document.title().trim_end_matches(" *"));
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
        Some(path)
    } else {
        None
    };
    match save_to(state, path.as_deref()) {
        Ok(_) => true,
        Err(e) => {
            error_dialog("Could not save map", &e.to_string());
            false
        }
    }
}

/// Opens the map at `path`, with an importer if its extension is another
/// tool's; returns a status line. The open map is dropped without asking.
pub fn open_file(s: &mut State, path: &Path) -> Result<String, DocumentError> {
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
        return import_map(s, importer.as_ref(), path);
    }
    let doc = Document::open(s.services.repository.as_ref(), path).map_err(|error| {
        DocumentError::File {
            path: path.to_path_buf(),
            error,
        }
    })?;
    s.set_document(doc);
    s.status = format!("Opened {}", path.display());
    Ok(s.status.clone())
}

/// Opens a map from another tool as a new, unsaved map; what couldn't be
/// taken over goes to the status line.
fn import_map(
    s: &mut State,
    importer: &dyn Importer,
    path: &Path,
) -> Result<String, DocumentError> {
    let State {
        services, assets, ..
    } = s;
    let library = assets.library.borrow();
    let result = importer.import(path, services.ids.as_mut(), library.as_ref());
    drop(library);
    let imported = result.map_err(|error| DocumentError::Import {
        path: path.to_path_buf(),
        error,
    })?;
    s.set_document(Document::recovered(imported.scene, None));
    let notes = if imported.warnings.is_empty() {
        String::new()
    } else {
        format!(" – {}", imported.warnings.join("; "))
    };
    s.status = format!("Imported {}{notes}", path.display());
    Ok(s.status.clone())
}

/// Starts a new map of `size` cells; the open map is dropped without asking.
pub fn new_document(s: &mut State, size: Point) {
    let scene = new_scene_of(s.services.ids.as_mut(), size);
    s.set_document(Document::new(scene));
    s.status = format!("New map, {} × {} cells", size.x, size.y);
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    let new_map = with_state(ui, state, |_, s, (width, height): (i32, i32)| {
        if confirm_discard(s) {
            let size = Point::new(f64::from(width.max(1)), f64::from(height.max(1)));
            new_document(s, size);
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
        if let Err(e) = open_file(s, &path) {
            error_dialog("Could not open map", &e.to_string());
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
