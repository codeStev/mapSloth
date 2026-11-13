//! Notes.

use super::*;

/// Adds a keyed note, after the others or at a given position.
#[derive(Debug, Clone, PartialEq)]
pub struct AddNoteCommand {
    /// The note to add (its id must be new).
    pub note: Note,
    /// Position in the note list; `None` = last.
    pub at: Option<usize>,
}

impl Command for AddNoteCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        if scene.note(self.note.id).is_some() {
            return Err(CommandError::DuplicateNote(self.note.id));
        }
        let index = self.at.unwrap_or(scene.notes.len()).min(scene.notes.len());
        scene.notes.insert(index, self.note.clone());
        Ok(Box::new(RemoveNoteCommand { id: self.note.id }))
    }

    fn label(&self) -> &'static str {
        "add note"
    }
}

/// Removes a keyed note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoveNoteCommand {
    /// The note to remove.
    pub id: NoteId,
}

impl Command for RemoveNoteCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let index = scene
            .notes
            .iter()
            .position(|n| n.id == self.id)
            .ok_or(CommandError::UnknownNote(self.id))?;
        let note = scene.notes.remove(index);
        Ok(Box::new(AddNoteCommand {
            note,
            at: Some(index),
        }))
    }

    fn label(&self) -> &'static str {
        "remove note"
    }
}

/// Replaces a keyed note (same id): key, position, texts.
#[derive(Debug, Clone, PartialEq)]
pub struct SetNoteCommand {
    /// The note's new state.
    pub note: Note,
}

impl Command for SetNoteCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let note = scene
            .notes
            .iter_mut()
            .find(|n| n.id == self.note.id)
            .ok_or(CommandError::UnknownNote(self.note.id))?;
        let previous = std::mem::replace(note, self.note.clone());
        Ok(Box::new(SetNoteCommand { note: previous }))
    }

    fn label(&self) -> &'static str {
        "edit note"
    }
}
