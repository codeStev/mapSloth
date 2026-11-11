//! Paths in the Select tool: select a path, drag its points, delete it
//! (the Path tool is in `mapsloth-tools`).

use mapsloth_application::{
    paths,
    snap::{self, SnapMode},
};
use mapsloth_domain::{geometry::Point, id::PathId};

use crate::{MainWindow, State, fill};

/// How close (logical pixels) a click must be to a point.
const REACH: f64 = 10.0;

impl State {
    /// `screen` in world units, snapped like polygon points (Ctrl: free).
    pub fn path_point(&mut self, ui: &MainWindow, screen: Point, ctrl: bool) -> Point {
        let world = self.screen_to_world(screen);
        if ctrl {
            return world;
        }
        let mode = usize::try_from(ui.get_snap_mode())
            .ok()
            .and_then(|i| SnapMode::ALL.get(i).copied())
            .unwrap_or_default();
        snap::snap_point_on(self.document.scene().grid.kind, world, mode)
    }
}

/// The point of the selected path under `screen`, for dragging.
pub fn point_under(s: &mut State, screen: Point) -> Option<(PathId, usize)> {
    let id = s.selection.path()?;
    let world = s.screen_to_world(screen);
    let reach = REACH / s.camera().zoom;
    paths::point_at(s.document.scene(), id, world, reach).map(|i| (id, i))
}

/// Moves point `index` of path `id` (within the drag's transaction).
pub fn drag_point(
    ui: &MainWindow,
    s: &mut State,
    id: PathId,
    index: usize,
    screen: Point,
    ctrl: bool,
) {
    let to = s.path_point(ui, screen, ctrl);
    let result = paths::edit_path(s.document.editor_mut(), id, |p| {
        if let Some(q) = p.points.get_mut(index) {
            *q = to;
        }
    });
    if let Err(e) = result {
        s.status = format!("Could not move the point: {e}");
    }
}

/// Forgets a selected path that no longer exists (e.g. after undo).
pub fn retain_selected(s: &mut State) {
    if let Some(id) = s.selection.path()
        && s.document.scene().path(id).is_none()
    {
        s.selection.set_path(None);
    }
}

/// Removes the selected path. Returns `false` if none is selected.
pub fn delete_selected(s: &mut State) -> bool {
    let Some(id) = s.selection.take_path() else {
        return false;
    };
    s.status = match paths::remove_path(s.document.editor_mut(), id) {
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
        .and_then(|id| s.document.scene().path(id))?;
    Some(fill::path(s, &path.points, path.closed))
}
