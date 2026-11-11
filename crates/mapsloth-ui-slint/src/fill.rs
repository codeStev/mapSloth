//! Floor fills in the Select tool, and drawing helpers shared by the tools
//! still in the UI (the Fill tool is in `mapsloth-tools`).

use std::fmt::Write;

use mapsloth_application::{fills, snap};
use mapsloth_domain::geometry::{Point, Rect};

use crate::{MainWindow, State};

impl State {
    /// A world point snapped like scale handles (Ctrl: free).
    fn fill_point(&mut self, ui: &MainWindow, world: Point, ctrl: bool) -> Point {
        if ctrl {
            return world;
        }
        let mode = usize::try_from(ui.get_snap_mode())
            .ok()
            .and_then(|i| snap::SnapMode::ALL.get(i).copied())
            .unwrap_or_default();
        snap::snap_point_on(self.document.scene().grid.kind, world, mode)
    }
}

/// Shows the rectangle being dragged (screen coordinates), snapped.
pub fn show_rect(ui: &MainWindow, s: &mut State, a: Point, b: Point, ctrl: bool) {
    let (a, b) = (s.screen_to_world(a), s.screen_to_world(b));
    let (a, b) = (s.fill_point(ui, a, ctrl), s.fill_point(ui, b, ctrl));
    let size = s.map_size;
    let camera = *s.camera();
    let rect = Rect::spanning(
        camera.world_to_screen(a, size),
        camera.world_to_screen(b, size),
    );
    ui.set_box_x(rect.min.x as f32);
    ui.set_box_y(rect.min.y as f32);
    ui.set_box_width((rect.max.x - rect.min.x) as f32);
    ui.set_box_height((rect.max.y - rect.min.y) as f32);
    ui.set_box_visible(true);
}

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
        && s.document.scene().fill(id).is_none()
    {
        s.selection.set_fill(None);
    }
}

/// Removes the selected fill. Returns `false` if none is selected.
pub fn delete_selected(s: &mut State) -> bool {
    let Some(id) = s.selection.take_fill() else {
        return false;
    };
    s.status = match fills::remove_fill(s.document.editor_mut(), id) {
        Ok(()) => "Fill deleted".into(),
        Err(e) => format!("Could not delete the fill: {e}"),
    };
    true
}
