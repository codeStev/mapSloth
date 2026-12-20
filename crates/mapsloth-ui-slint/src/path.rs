//! Paths in the Select tool: select a path, drag its points, delete it
//! (the Path tool is in `mapsloth-tools`).

use mapsloth_application::paths;

use crate::{State, fill};

/// Forgets a selected path that no longer exists (e.g. after undo).
pub fn retain_selected(s: &mut State) {
    if let Some(id) = s.selection.path()
        && s.session.document().scene().path(id).is_none()
    {
        s.selection.set_path(None);
    }
}

/// Removes the selected path. Returns `false` if none is selected.
pub fn delete_selected(s: &mut State) -> bool {
    let Some(id) = s.selection.take_path() else {
        return false;
    };
    s.status = match paths::remove_path(s.session.document_mut().editor_mut(), id) {
        Ok(()) => "Path deleted".into(),
        Err(e) => format!("Could not delete the path: {e}"),
    };
    true
}

/// The selected path's control points as a line, if any.
pub fn highlight(s: &State) -> Option<String> {
    let path = s
        .selection
        .path()
        .and_then(|id| s.session.document().scene().path(id))?;
    Some(fill::path(s, &path.points, path.closed))
}
