//! Keyed notes in the Select tool and their markers on the map (the Note
//! tool is in `mapsloth-tools`).

use slint::{ModelRc, VecModel};

use crate::{MainWindow, State, generated::NoteMarker};

/// Pushes the note markers (screen positions).
pub fn show(ui: &MainWindow, s: &State) {
    let Some(camera) = s.session.camera() else {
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
                selected: s.session.selection().note() == Some(n.id),
            }
        })
        .collect();
    ui.set_note_markers(ModelRc::new(VecModel::from(markers)));
}
