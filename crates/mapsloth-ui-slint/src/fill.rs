//! Floor fills in the Select tool, and drawing helpers shared by the tools
//! still in the UI (the Fill tool is in `mapsloth-tools`).

use std::fmt::Write;

use mapsloth_application::fills;
use mapsloth_domain::geometry::Point;

use crate::State;

/// SVG-like path commands for `points` in screen coordinates.
pub fn path(s: &State, points: &[Point], closed: bool) -> String {
    let Some(camera) = s.camera else {
        return String::new();
    };
    let mut out = String::new();
    for (i, p) in points.iter().enumerate() {
        let q = camera.world_to_screen(*p, s.map_size);
        let _ = write!(
            out,
            "{} {:.1} {:.1} ",
            if i == 0 { "M" } else { "L" },
            q.x,
            q.y
        );
    }
    if closed && points.len() > 2 {
        out.push('Z');
    }
    out
}

/// Forgets a selected fill that no longer exists (e.g. after undo).
pub fn retain_selected(s: &mut State) {
    if let Some(id) = s.selection.fill()
        && s.session.document().scene().fill(id).is_none()
    {
        s.selection.set_fill(None);
    }
}

/// Removes the selected fill. Returns `false` if none is selected.
pub fn delete_selected(s: &mut State) -> bool {
    let Some(id) = s.selection.take_fill() else {
        return false;
    };
    s.status = match fills::remove_fill(s.session.document_mut().editor_mut(), id) {
        Ok(()) => "Fill deleted".into(),
        Err(e) => format!("Could not delete the fill: {e}"),
    };
    true
}
