//! Use case: keyed notes (Note tool, Select tool, note editor).

use mapsloth_domain::{
    command::{AddNoteCommand, CommandError, RemoveNoteCommand, SetNoteCommand},
    geometry::Point,
    id::NoteId,
    note::{Note, next_key},
    opaque::Opaque,
    scene::Scene,
};

use crate::{editor::SceneEditor, ports::IdGenerator};

/// Adds a note at `position` with the next free number as key (one undo step).
pub fn place_note(
    editor: &mut SceneEditor,
    ids: &mut dyn IdGenerator,
    position: Point,
) -> Result<NoteId, CommandError> {
    let id = NoteId(ids.next_id());
    let key = next_key(editor.scene().notes.iter().map(|n| n.key.as_str()));
    let note = Note {
        id,
        key,
        position,
        title: String::new(),
        read_aloud: String::new(),
        gm_notes: String::new(),
        levels: vec![editor.scene().level.id],
        opaque: Opaque::default(),
    };
    editor.execute(&AddNoteCommand { note, at: None })?;
    Ok(id)
}

/// The note whose marker is nearest to `p`, within `reach`.
pub fn note_at(scene: &Scene, p: Point, reach: f64) -> Option<NoteId> {
    scene
        .level_notes()
        .map(|n| (n.id, (n.position.x - p.x).hypot(n.position.y - p.y)))
        .filter(|(_, d)| *d <= reach)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(id, _)| id)
}

/// Changes note `id` with `change`; does nothing if it didn't change.
pub fn edit_note(
    editor: &mut SceneEditor,
    id: NoteId,
    change: impl FnOnce(&mut Note),
) -> Result<(), CommandError> {
    let current = editor
        .scene()
        .note(id)
        .cloned()
        .ok_or(CommandError::UnknownNote(id))?;
    let mut note = current.clone();
    change(&mut note);
    if note == current {
        return Ok(());
    }
    editor.execute(&SetNoteCommand { note })
}

/// Removes note `id` (one undo step).
pub fn remove_note(editor: &mut SceneEditor, id: NoteId) -> Result<(), CommandError> {
    editor.execute(&RemoveNoteCommand { id })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        document::{Document, new_scene},
        ports::SequentialIdGenerator,
    };

    #[test]
    fn notes_are_numbered_found_edited_and_removed() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let first = place_note(doc.editor_mut(), &mut ids, Point::new(2.0, 2.0)).unwrap();
        let second = place_note(doc.editor_mut(), &mut ids, Point::new(6.0, 2.0)).unwrap();
        assert_eq!(doc.scene().note(second).unwrap().key, "2");
        assert_eq!(
            note_at(doc.scene(), Point::new(5.8, 2.1), 0.5),
            Some(second)
        );

        let revision = doc.editor().revision();
        edit_note(doc.editor_mut(), first, |n| n.title = String::new()).unwrap();
        assert_eq!(doc.editor().revision(), revision, "no change, no undo step");
        edit_note(doc.editor_mut(), first, |n| n.title = "Shrine".into()).unwrap();
        assert_eq!(doc.scene().note(first).unwrap().title, "Shrine");

        remove_note(doc.editor_mut(), first).unwrap();
        assert_eq!(doc.scene().notes.len(), 1);
        let third = place_note(doc.editor_mut(), &mut ids, Point::new(1.0, 1.0)).unwrap();
        assert_eq!(doc.scene().note(third).unwrap().key, "3");
    }
}
