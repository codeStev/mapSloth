//! New, open and save: the session decides (ADR-0098), the desktop asks
//! the user with native dialogs (ADR-0022).

use std::path::{Path, PathBuf};

use mapsloth_domain::geometry::Point;
use mapsloth_plugin_api::DocumentError;
use mapsloth_session::{Answer, Context, Event, Intent, PathRequest, SaveChoice};
use rfd::{FileDialog, MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use slint::{CloseRequestResponse, ComponentHandle};

use crate::{MainWindow, Shared, State, action, settings, with_state};

pub fn error_dialog(title: &str, message: &str) {
    MessageDialog::new()
        .set_level(MessageLevel::Error)
        .set_title(title)
        .set_description(message)
        .show();
}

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

/// Gives `intent` to the session and answers its questions with native
/// dialogs until it asks nothing more; then shows its status line and,
/// if another map is open now, starts it afresh in the window.
pub fn send(s: &mut State, intent: Intent) {
    let generation = s.session.document().generation();
    let mut next = Some(intent);
    while let Some(intent) = next.take() {
        {
            let State {
                session,
                services,
                assets,
                ..
            } = &mut *s;
            let library = assets.library.borrow();
            let mut cx = Context {
                ids: services.ids.as_mut(),
                library: library.as_ref(),
            };
            session.dispatch(intent, &mut cx);
        }
        while let Some(event) = s.session.next_event() {
            if let Some(answer) = show(event) {
                next = Some(Intent::Answer(answer));
            }
        }
    }
    s.after_session(generation);
}

/// Shows `event`; a question's answer comes back.
fn show(event: Event) -> Option<Answer> {
    match event {
        Event::AskSaveChanges { map } => {
            let answer = MessageDialog::new()
                .set_level(MessageLevel::Warning)
                .set_title("Unsaved changes")
                .set_description(format!("Save changes to “{map}” first?"))
                .set_buttons(MessageButtons::YesNoCancel)
                .show();
            Some(Answer::SaveChanges(match answer {
                MessageDialogResult::Yes => SaveChoice::Save,
                MessageDialogResult::No => SaveChoice::Discard,
                _ => SaveChoice::Cancel,
            }))
        }
        Event::AskPath(PathRequest::Open { filters }) => {
            let mut dialog = FileDialog::new();
            for f in &filters {
                dialog = dialog.add_filter(&f.name, &f.extensions);
            }
            Some(Answer::Path(dialog.pick_file()))
        }
        Event::AskPath(PathRequest::Save { suggested, filter }) => Some(Answer::Path(
            FileDialog::new()
                .add_filter(&filter.name, &filter.extensions)
                .set_file_name(suggested)
                .save_file(),
        )),
        Event::AskRestore { map, file, saved } => {
            let place = file
                .map(|p| format!(" ({})", p.display()))
                .unwrap_or_default();
            let answer = MessageDialog::new()
                .set_level(MessageLevel::Warning)
                .set_title("Restore unsaved changes?")
                .set_description(format!(
                    "MapSloth closed without saving “{map}”{place}. The last autosave is from {saved}.\n\nRestore it? “No” deletes the autosave."
                ))
                .set_buttons(MessageButtons::YesNo)
                .show();
            Some(Answer::Restore(answer == MessageDialogResult::Yes))
        }
        Event::Error { title, message } => {
            error_dialog(&title, &message);
            None
        }
    }
}

/// Asks to save the open map's changes before it is closed or replaced.
/// Returns `false` if the user cancelled.
pub fn confirm_discard(s: &mut State) -> bool {
    send(s, Intent::Close);
    s.session.take_close_allowed()
}

/// Saves the map, to `path` if given, without asking; returns where it was
/// saved (for services, ADR-0041).
pub fn save_to(s: &mut State, path: Option<&Path>) -> Result<PathBuf, DocumentError> {
    let saved = s.session.save_to(path);
    s.after_session(s.session.document().generation());
    saved
}

/// Opens the map at `path` without asking about the open one; returns the
/// status line (for services, ADR-0041).
pub fn open_file(s: &mut State, path: &Path) -> Result<String, DocumentError> {
    let generation = s.session.document().generation();
    let opened = {
        let State {
            session,
            services,
            assets,
            ..
        } = &mut *s;
        let library = assets.library.borrow();
        let mut cx = Context {
            ids: services.ids.as_mut(),
            library: library.as_ref(),
        };
        session.open(path, &mut cx)
    };
    s.after_session(generation);
    opened
}

/// Starts a new map of `size` cells without asking about the open one
/// (for services, ADR-0041).
pub fn new_document(s: &mut State, size: Point) {
    let generation = s.session.document().generation();
    {
        let State {
            session,
            services,
            assets,
            ..
        } = &mut *s;
        let library = assets.library.borrow();
        let mut cx = Context {
            ids: services.ids.as_mut(),
            library: library.as_ref(),
        };
        session.new_map(size, &mut cx);
    }
    s.after_session(generation);
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    let new_map = with_state(ui, state, |_, s, (width, height): (i32, i32)| {
        let size = Point::new(f64::from(width.max(1)), f64::from(height.max(1)));
        send(s, Intent::NewMap(size));
    });
    ui.on_new_map(move |width, height| new_map((width, height)));
    ui.on_open_map(action(ui, state, |_, s| send(s, Intent::OpenMap)));
    ui.on_save_map(action(ui, state, |_, s| send(s, Intent::SaveMap)));
    ui.on_save_map_as(action(ui, state, |_, s| send(s, Intent::SaveMapAs)));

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
