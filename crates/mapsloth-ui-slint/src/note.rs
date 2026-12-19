//! Keyed notes in the Select tool and their markers on the map (the Note
//! tool is in `mapsloth-tools`).

use mapsloth_application::notes;
use slint::{ModelRc, VecModel};

use crate::{MainWindow, State, generated::NoteMarker};

/// Forgets a selected note that no longer exists (e.g. after undo).
pub fn retain_selected(s: &mut State) {
    if let Some(id) = s.selection.note()
        && s.session.document().scene().note(id).is_none()
    {
        s.selection.set_note(None);
    }
}

/// Removes the selected note. Returns `false` if none is selected.
pub fn delete_selected(s: &mut State) -> bool {
    let Some(id) = s.selection.take_note() else {
        return false;
    };
    s.status = match notes::remove_note(s.session.document_mut().editor_mut(), id) {
        Ok(()) => "Note deleted".into(),
        Err(e) => format!("Could not delete the note: {e}"),
    };
    true
}

/// Pushes the note markers (screen positions).
pub fn show(ui: &MainWindow, s: &State) {
    let Some(camera) = s.camera else {
        return;
    };
    let markers: Vec<NoteMarker> = s
        .session
        .document()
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
}
