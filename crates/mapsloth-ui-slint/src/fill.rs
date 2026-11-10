//! The Fill tool: cover rectangles, polygons or the whole map with the
//! picked asset as a repeating floor texture.

use std::fmt::Write;

use mapsloth_application::{fills, snap};
use mapsloth_domain::{
    fill::rectangle,
    geometry::{Point, Rect},
};

use crate::{MainWindow, Shared, State, action};

/// How close (logical pixels) a click must be to the first point to close
/// the polygon.
const CLOSE_REACH: f64 = 8.0;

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
        snap::snap_point(world, mode)
    }
}

/// Adds a fill with the picked texture.
pub fn create(s: &mut State, polygon: Vec<Point>) {
    let Some(texture) = s.selected_asset.clone() else {
        s.status = "Pick a floor texture in the Assets panel first".into();
        return;
    };
    let State {
        services, document, ..
    } = s;
    s.status = match document.add_fill(services.ids.as_mut(), texture, polygon, 1.0, None) {
        Ok(id) => {
            s.selected_fill = Some(id);
            "Fill added – Delete removes it".into()
        }
        Err(e) => format!("Could not add the fill: {e}"),
    };
}

/// A rectangle dragged from `a` to `b` (screen); empty rectangles are ignored.
pub fn create_rect(ui: &MainWindow, s: &mut State, a: Point, b: Point, ctrl: bool) {
    let (a, b) = (s.screen_to_world(a), s.screen_to_world(b));
    let (a, b) = (s.fill_point(ui, a, ctrl), s.fill_point(ui, b, ctrl));
    let rect = Rect::spanning(a, b);
    if rect.max.x - rect.min.x < 1e-6 || rect.max.y - rect.min.y < 1e-6 {
        s.status = "The rectangle is empty – drag across at least one cell".into();
        return;
    }
    create(s, rectangle(rect));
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

/// A click in the Fill tool: adds a polygon point, or closes the polygon
/// when it hits the first point.
pub fn click(ui: &MainWindow, s: &mut State, screen: Point, ctrl: bool) {
    if let Some(&first) = s.fill_draft.first() {
        let first_screen = s.world_to_screen(first);
        let near = (first_screen.x - screen.x).hypot(first_screen.y - screen.y) <= CLOSE_REACH;
        if near && s.fill_draft.len() >= 3 {
            finish(s);
            return;
        }
    }
    let world = s.screen_to_world(screen);
    let p = s.fill_point(ui, world, ctrl);
    s.fill_draft.push(p);
    s.status = format!(
        "{} points – click the first point or press Enter to fill, Esc to cancel",
        s.fill_draft.len()
    );
}

/// Turns the polygon being drawn into a fill.
pub fn finish(s: &mut State) {
    let polygon = std::mem::take(&mut s.fill_draft);
    if polygon.len() < 3 {
        s.status = "A fill needs at least three points".into();
        return;
    }
    create(s, polygon);
}

/// SVG-like path commands for `points` in screen coordinates.
fn path(s: &State, points: &[Point], closed: bool) -> String {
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

/// Pushes the outlines of the polygon being drawn and the selected fill.
pub fn show_outlines(ui: &MainWindow, s: &State) {
    ui.set_draft_path(path(s, &s.fill_draft, false).into());
    let selected = s
        .selected_fill
        .and_then(|id| s.document.scene().fill(id))
        .map(|f| path(s, &f.polygon, true))
        .unwrap_or_default();
    ui.set_selected_fill_path(selected.into());
}

/// Forgets a selected fill that no longer exists (e.g. after undo).
pub fn retain_selected(s: &mut State) {
    if let Some(id) = s.selected_fill
        && s.document.scene().fill(id).is_none()
    {
        s.selected_fill = None;
    }
}

/// Removes the selected fill. Returns `false` if none is selected.
pub fn delete_selected(s: &mut State) -> bool {
    let Some(id) = s.selected_fill.take() else {
        return false;
    };
    s.status = match fills::remove_fill(s.document.editor_mut(), id) {
        Ok(()) => "Fill deleted".into(),
        Err(e) => format!("Could not delete the fill: {e}"),
    };
    true
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    ui.on_fill_map(action(ui, state, |_, s| {
        let size = s.document.scene().size;
        create(
            s,
            rectangle(Rect::spanning(Point::default(), Point::new(size.x, size.y))),
        );
    }));
    ui.on_confirm(action(ui, state, |_, s| {
        if !s.fill_draft.is_empty() {
            finish(s);
        }
    }));
}
