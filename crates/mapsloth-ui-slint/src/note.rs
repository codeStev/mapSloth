//! The Note tool and the note editor: numbered markers on the map with a
//! title, read-aloud text and GM notes. Typing in the editor is one undo
//! step per note until something else happens.

use mapsloth_application::notes;
use mapsloth_domain::{geometry::Point, id::NoteId};
use slint::{ModelRc, SharedString, VecModel};

use crate::{
    MainWindow, Shared, State,
    generated::{NoteMarker, NoteRow},
    with_state,
};

/// How close (logical pixels) a click must be to a note marker to hit it.
pub const NOTE_REACH: f64 = 14.0;

/// A click in the Note tool: a new note there, selected for editing.
pub fn click(ui: &MainWindow, s: &mut State, screen: Point, ctrl: bool) {
    let at = s.light_point(ui, screen, ctrl);
    let State {
        services, document, ..
    } = s;
    s.status = match notes::place_note(document.editor_mut(), services.ids.as_mut(), at) {
        Ok(id) => {
            s.selection.set_note(Some(id));
            "Note added – fill in its title and texts on the right".into()
        }
        Err(e) => format!("Could not add the note: {e}"),
    };
}

/// Ends a run of typing in the note editor (one undo step).
pub fn finish_typing(s: &mut State) {
    if s.note_typing {
        s.note_typing = false;
        s.document.editor_mut().commit_transaction();
    }
}

/// Moves note `id` to `to` (within the drag's transaction).
pub fn drag_to(s: &mut State, id: NoteId, to: Point) {
    if let Err(e) = notes::edit_note(s.document.editor_mut(), id, |n| n.position = to) {
        s.status = format!("Could not move the note: {e}");
    }
}

/// Forgets a selected note that no longer exists (e.g. after undo).
pub fn retain_selected(s: &mut State) {
    if let Some(id) = s.selection.note()
        && s.document.scene().note(id).is_none()
    {
        s.selection.set_note(None);
    }
}

/// Removes the selected note. Returns `false` if none is selected.
pub fn delete_selected(s: &mut State) -> bool {
    let Some(id) = s.selection.take_note() else {
        return false;
    };
    finish_typing(s);
    s.status = match notes::remove_note(s.document.editor_mut(), id) {
        Ok(()) => "Note deleted".into(),
        Err(e) => format!("Could not delete the note: {e}"),
    };
    true
}

/// Pushes the note markers (screen positions) and, when the selection
/// changed or the note changed outside the editor, the editor's fields.
pub fn show(ui: &MainWindow, s: &State) {
    let Some(camera) = s.camera else {
        return;
    };
    let markers: Vec<NoteMarker> = s
        .document
        .scene()
        .level_notes()
        .map(|n| {
            let p = camera.world_to_screen(n.position, s.map_size);
            NoteMarker {
                x: p.x as f32,
                y: p.y as f32,
                key: n.key.as_str().into(),
                selected: s.selection.note() == Some(n.id),
            }
        })
        .collect();
    ui.set_note_markers(ModelRc::new(VecModel::from(markers)));
    let rows: Vec<NoteRow> = s
        .document
        .scene()
        .level_notes()
        .map(|n| NoteRow {
            key: n.key.as_str().into(),
            title: n.title.as_str().into(),
            selected: s.selection.note() == Some(n.id),
        })
        .collect();
    ui.set_note_rows(ModelRc::new(VecModel::from(rows)));

    let note = s
        .selection
        .note()
        .and_then(|id| s.document.scene().note(id));
    ui.set_note_selected(note.is_some());
    let shown = (s.selection.note(), s.document.editor().revision());
    let changed =
        s.shown_note.get().0 != shown.0 || (!s.note_typing && s.shown_note.get() != shown);
    if changed {
        s.shown_note.set(shown);
        if let Some(n) = note {
            ui.set_note_key(n.key.as_str().into());
            ui.set_note_title(n.title.as_str().into());
            ui.set_note_read_aloud(n.read_aloud.as_str().into());
            ui.set_note_gm_notes(n.gm_notes.as_str().into());
        }
    }
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    // The note list: select a note and center the view on it.
    ui.on_note_picked(with_state(ui, state, |_, s, index: i32| {
        finish_typing(s);
        let Some((id, at)) = usize::try_from(index).ok().and_then(|i| {
            s.document
                .scene()
                .level_notes()
                .nth(i)
                .map(|n| (n.id, n.position))
        }) else {
            return;
        };
        s.selection.clear();
        s.selection.set_wall(None);
        s.selection.set_door(None);
        s.selection.set_light(None);
        s.selection.set_note(Some(id));
        if let Some(camera) = s.camera.as_mut() {
            camera.center = at;
        }
    }));
    let edited = with_state(
        ui,
        state,
        |_, s, (field, text): (SharedString, SharedString)| {
            let Some(id) = s.selection.note() else {
                return;
            };
            if !s.note_typing {
                s.document.editor_mut().begin_transaction("edit note");
                s.note_typing = true;
            }
            let text = text.to_string();
            let result = notes::edit_note(s.document.editor_mut(), id, |n| match field.as_str() {
                "key" => n.key = text,
                "title" => n.title = text,
                "read-aloud" => n.read_aloud = text,
                _ => n.gm_notes = text,
            });
            if let Err(e) = result {
                s.status = format!("Could not edit the note: {e}");
            }
        },
    );
    ui.on_note_edited(move |field, text| edited((field, text)));
    let done = with_state(ui, state, |_, s, ()| finish_typing(s));
    ui.on_note_edited_done(move || done(()));
}
