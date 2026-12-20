//! Paths in the Select tool: select a path, drag its points, delete it
//! (the Path tool is in `mapsloth-tools`).

use crate::{State, fill};

/// The selected path's control points as a line, if any.
pub fn highlight(s: &State) -> Option<String> {
    let path = s
        .session
        .selection()
        .path()
        .and_then(|id| s.session.document().scene().path(id))?;
    Some(fill::path(s, &path.points, path.closed))
}
