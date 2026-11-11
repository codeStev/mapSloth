//! The Path tool and path editing: draw a road point by point with the
//! texture in the tool's slot; select a path, drag its points, delete it.

use mapsloth_application::{
    paths,
    snap::{self, SnapMode},
};
use mapsloth_domain::{geometry::Point, id::PathId, scene::ContentHash};
use slint::{Image, SharedString};

use crate::{MainWindow, Shared, State, action, fill, with_state};

/// Path widths in the width menu, in grid cells.
const WIDTHS: [f64; 6] = [0.5, 1.0, 1.5, 2.0, 3.0, 4.0];
/// How close (logical pixels) a click must be to a point.
const REACH: f64 = 10.0;

fn width(ui: &MainWindow) -> f64 {
    usize::try_from(ui.get_path_width())
        .ok()
        .and_then(|i| WIDTHS.get(i).copied())
        .unwrap_or(1.5)
}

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

/// A click in the Path tool: adds a point; the last point again finishes.
pub fn click(ui: &MainWindow, s: &mut State, screen: Point, ctrl: bool) {
    if let Some(last) = s.path_draft.last().copied()
        && s.path_draft.len() >= 2
    {
        let q = s.world_to_screen(last);
        if (q.x - screen.x).hypot(q.y - screen.y) <= REACH {
            finish(ui, s);
            return;
        }
    }
    let p = s.path_point(ui, screen, ctrl);
    s.path_draft.push(p);
    s.status = format!(
        "{} points – click the last point again or press Enter to finish, Esc to cancel",
        s.path_draft.len()
    );
}

/// Turns the points drawn so far into a path with the picked texture.
pub fn finish(ui: &MainWindow, s: &mut State) {
    let points = std::mem::take(&mut s.path_draft);
    if points.len() < 2 {
        s.status = "A path needs at least two points".into();
        return;
    }
    let Some(texture) = s.path_texture.clone().or_else(|| s.selected_asset.clone()) else {
        s.status = "Put a texture into the Path tool's slot first (click or drop an asset)".into();
        return;
    };
    let State {
        services, document, ..
    } = s;
    s.status = match paths::add_path(
        document.editor_mut(),
        services.ids.as_mut(),
        points,
        width(ui),
        texture,
    ) {
        Ok(id) => {
            s.selection.set_path(Some(id));
            "Path added".into()
        }
        Err(e) => format!("Could not add the path: {e}"),
    };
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

/// Puts `hash` into the Path tool's texture slot.
pub fn set_texture(s: &mut State, hash: ContentHash) {
    s.status = format!(
        "Paths use “{}” – click points on the map",
        s.assets.name(&hash)
    );
    s.path_texture = Some(hash);
}

/// Shows the Path tool's texture slot.
pub fn show(ui: &MainWindow, s: &State) {
    let Some(hash) = &s.path_texture else {
        ui.set_path_texture_name("Empty – drop or click a texture".into());
        ui.set_path_texture_image(Image::default());
        return;
    };
    // A thumbnail still decoding shows on the refresh after images-ready.
    let (image, _) = s.assets.thumbnail(hash);
    ui.set_path_texture_name(s.assets.name(hash).into());
    ui.set_path_texture_image(image);
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    ui.on_path_texture_dropped(with_state(ui, state, |_, s, hash: SharedString| {
        if let Some(hash) = ContentHash::parse(&hash) {
            set_texture(s, hash);
        }
    }));
    ui.on_path_use_picked(action(ui, state, |_, s| match s.selected_asset.clone() {
        Some(hash) => set_texture(s, hash),
        None => s.status = "Pick an asset in the Assets panel first".into(),
    }));
}
