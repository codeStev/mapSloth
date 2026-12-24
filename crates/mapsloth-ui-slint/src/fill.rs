//! Floor fills in the Select tool, and drawing helpers shared by the tools
//! still in the UI (the Fill tool is in `mapsloth-tools`).

use std::fmt::Write;

use mapsloth_session::domain::geometry::Point;

use crate::State;

/// SVG-like path commands for `points` in screen coordinates.
pub fn path(s: &State, points: &[Point], closed: bool) -> String {
    let Some(camera) = s.session.camera() else {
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
