//! New, open and save: the session decides (ADR-0098), the desktop asks
//! the user with native dialogs (ADR-0022) for it (`intents.rs` sends).

use std::path::Path;

use mapsloth_session::domain::geometry::Point;
use mapsloth_session::plugin_api::DocumentError;
use mapsloth_session::{Answer, Event, Intent, PathRequest, SaveChoice};
use rfd::{FileDialog, MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use slint::{CloseRequestResponse, ComponentHandle};

use crate::{
    MainWindow, Shared, State, action,
    intents::{send, with_session},
    settings, with_state,
};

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

/// Shows `event`; a question's answer comes back.
pub fn show(event: Event) -> Option<Answer> {
    #[cfg(test)]
    if let Some(answer) = scripted::answer(&event) {
        return answer;
    }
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
        Event::AskPacks { filter } => Some(Answer::Paths(
            FileDialog::new()
                .set_title("Import Dungeondraft packs")
                .add_filter(&filter.name, &filter.extensions)
                .pick_files()
                .unwrap_or_default(),
        )),
        Event::AskPath(PathRequest::Folder) => Some(Answer::Path(
            FileDialog::new()
                .set_title("Import a folder of images")
                .pick_folder(),
        )),
        Event::AskImportRestricted { packs } => {
            let list = packs
                .iter()
                .map(|n| format!("• {n}"))
                .collect::<Vec<_>>()
                .join("\n");
            let answer = MessageDialog::new()
                .set_level(MessageLevel::Info)
                .set_title("Packs asking not to be read")
                .set_description(format!(
                    "The authors of these packs ask other mapping software not to read them:\n\n{list}\n\nImport them anyway for your own use?"
                ))
                .set_buttons(MessageButtons::OkCancelCustom(
                    "Import anyway".into(),
                    "Cancel".into(),
                ))
                .show();
            Some(Answer::ImportRestricted(
                answer == MessageDialogResult::Custom("Import anyway".into()),
            ))
        }
        Event::AskPath(PathRequest::Export { suggested, filters }) => {
            let mut dialog = FileDialog::new().set_file_name(suggested);
            for f in &filters {
                dialog = dialog.add_filter(&f.name, &f.extensions);
            }
            Some(Answer::Path(dialog.save_file()))
        }
        Event::AskReplaceFiles { folder, files } => {
            let answer = MessageDialog::new()
                .set_level(MessageLevel::Warning)
                .set_title("Replace files?")
                .set_description(format!(
                    "The export would replace {} in {}:\n\n{}",
                    if files.len() == 1 {
                        "this file".to_string()
                    } else {
                        format!("these {} files", files.len())
                    },
                    folder.display(),
                    files.join("\n")
                ))
                .set_buttons(MessageButtons::YesNo)
                .show();
            Some(Answer::ReplaceFiles(answer == MessageDialogResult::Yes))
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
        // Not for dialogs (`intents.rs` plays them).
        Event::AskUpdateScene { name, world } => Some(Answer::SendScene(
            MessageDialog::new()
                .set_level(MessageLevel::Info)
                .set_title("Update the scene?")
                .set_description(format!(
                    "“{world}” has the scene “{name}” from an earlier send. Update it?\n\n\
                     MapSloth replaces its own walls, doors, lights, regions and images; \
                     tokens, notes and what you added in Foundry stay."
                ))
                .set_buttons(MessageButtons::YesNo)
                .show()
                == MessageDialogResult::Yes,
        )),
        Event::AskReplaceScene { world } => Some(Answer::SendScene(
            MessageDialog::new()
                .set_level(MessageLevel::Warning)
                .set_title("Replace that scene's walls and lights?")
                .set_description(format!(
                    "MapSloth didn't send the scene picked in “{world}”. Updating it with this map \
                     replaces all its walls, doors, lights, regions and levels (and their images); \
                     tokens, notes, tiles and drawings stay.\n\nUpdate it?"
                ))
                .set_buttons(MessageButtons::YesNo)
                .show()
                == MessageDialogResult::Yes,
        )),
        Event::AskShrinkMap { lost } => Some(Answer::ShrinkMap(confirm_outside(&lost))),
        Event::AskRemoveTerrain { level } => {
            let answer = MessageDialog::new()
                .set_level(MessageLevel::Warning)
                .set_title("Remove the terrain?")
                .set_description(format!(
                    "Removes everything painted with the Terrain tool on the ground of {level}. It gets transparent there (levels below show through in VTTs). Undo brings it back."
                ))
                .set_buttons(MessageButtons::OkCancel)
                .show();
            Some(Answer::RemoveTerrain(answer == MessageDialogResult::Ok))
        }
        Event::PreviewSound(_)
        | Event::SearchAssets { .. }
        | Event::LibraryImported
        | Event::FillSendFields { .. }
        | Event::FillConnFields { .. }
        | Event::ConnKeyTaken
        | Event::FolderCreated
        | Event::CloseSendDialog
        | Event::SendTargetReset
        | Event::OpenVttConnections
        | Event::OpenSendDialog(_)
        | Event::WindowCommand(_) => None,
    }
}

/// Asks to save the open map's changes before it is closed or replaced.
/// Returns `false` if the user cancelled.
pub fn confirm_discard(ui: &MainWindow, s: &mut State) -> bool {
    send(ui, s, Intent::Close);
    s.session.take_close_allowed()
}

/// Opens the map at `path` without asking about the open one; returns the
/// status line (for services, ADR-0041).
pub fn open_file(ui: &MainWindow, s: &mut State, path: &Path) -> Result<String, DocumentError> {
    let generation = s.session.document().generation();
    let opened = with_session(ui, s, |session, cx| session.open(path, cx));
    s.after_session(generation);
    opened
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    let new_map = with_state(ui, state, |ui, s, (width, height): (i32, i32)| {
        let size = Point::new(f64::from(width.max(1)), f64::from(height.max(1)));
        send(ui, s, Intent::NewMap(size));
    });
    ui.on_new_map(move |width, height| new_map((width, height)));
    ui.on_open_map(action(ui, state, |ui, s| {
        send(ui, s, Intent::OpenMap);
    }));
    ui.on_save_map(action(ui, state, |ui, s| {
        send(ui, s, Intent::SaveMap);
    }));
    ui.on_save_map_as(action(ui, state, |ui, s| {
        send(ui, s, Intent::SaveMapAs);
    }));

    let (state, weak) = (state.clone(), ui.as_weak());
    ui.window().on_close_requested(move || {
        let Some(ui) = weak.upgrade() else {
            return CloseRequestResponse::HideWindow;
        };
        let mut s = state.borrow_mut();
        if confirm_discard(&ui, &mut s) {
            settings::save(&ui, &mut s);
            CloseRequestResponse::HideWindow
        } else {
            CloseRequestResponse::KeepWindowShown
        }
    });
}

/// Answers for the scenario runner (ADR-0108): while [`scripted::SCRIPTED`]
/// is set, questions are answered from its replies, never with a native
/// dialog.
#[cfg(test)]
pub(crate) mod scripted {
    use std::{cell::RefCell, collections::VecDeque, path::PathBuf};

    use mapsloth_session::scenario::{self, Reply};
    use mapsloth_session::{Answer, Event};

    /// A running scenario's answers.
    pub(crate) struct Scripted {
        /// The replies left, in order.
        pub replies: VecDeque<Reply>,
        /// Where files go.
        pub folder: PathBuf,
        /// Questions no reply answered.
        pub unanswered: Vec<String>,
    }

    thread_local! {
        pub(crate) static SCRIPTED: RefCell<Option<Scripted>> = const { RefCell::new(None) };
    }

    /// The scripted answer to `event`, if a scenario runs (`Some(None)`:
    /// it had none).
    pub(super) fn answer(event: &Event) -> Option<Option<Answer>> {
        SCRIPTED.with(|s| {
            let mut s = s.borrow_mut();
            let s = s.as_mut()?;
            let answer = s
                .replies
                .front()
                .and_then(|reply| scenario::answer(*reply, event, &s.folder));
            match answer {
                Some(_) => {
                    s.replies.pop_front();
                }
                None => s.unanswered.push(format!("{event:?}")),
            }
            Some(answer)
        })
    }
}
