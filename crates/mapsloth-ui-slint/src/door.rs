//! Doors in the Select tool: select them, resize them by their ends,
//! toggle them open (the Door tool is in `mapsloth-tools`).

use mapsloth_application::doors;
use mapsloth_domain::{geometry::Point, id::DoorId, scene::DistanceUnit};

use crate::{MainWindow, Shared, State, action, fill, light, wall::WALL_REACH};

/// Forgets a selected door that no longer exists (e.g. after undo).
pub fn retain_selected(s: &mut State) {
    if let Some(id) = s.selection.door()
        && s.document.scene().door(id).is_none()
    {
        s.selection.set_door(None);
    }
}

/// Removes the selected door. Returns `false` if none is selected.
pub fn delete_selected(s: &mut State) -> bool {
    let Some(id) = s.selection.take_door() else {
        return false;
    };
    s.status = match doors::remove_door(s.document.editor_mut(), id) {
        Ok(()) => "Door deleted".into(),
        Err(e) => format!("Could not delete the door: {e}"),
    };
    true
}

/// The end (0 = start, 1 = end) of the selected door under screen point
/// `p`, if any: dragging it resizes the door.
pub fn end_under(s: &State, p: Point) -> Option<(DoorId, usize)> {
    let (id, ends) = selected_ends(s)?;
    let camera = s.camera?;
    ends.iter()
        .position(|e| {
            let q = camera.world_to_screen(*e, s.map_size);
            (q.x - p.x).hypot(q.y - p.y) <= WALL_REACH
        })
        .map(|end| (id, end))
}

/// The selected door and its two ends in world units.
pub fn selected_ends(s: &State) -> Option<(DoorId, [Point; 2])> {
    let scene = s.document.scene();
    let door = s.selection.door().and_then(|id| scene.door(id))?;
    let (a, b) = door.endpoints(scene.wall(door.wall)?)?;
    Some((door.id, [a, b]))
}

/// "Door 3 ft wide" for door `id`.
pub fn width_status(s: &State, id: DoorId) -> String {
    let scene = s.document.scene();
    let Some((a, b)) = scene
        .door(id)
        .and_then(|d| d.endpoints(scene.wall(d.wall)?))
    else {
        return String::new();
    };
    let cells = (b.x - a.x).hypot(b.y - a.y);
    let length = (cells * scene.grid.cell_size * 10.0).round() / 10.0;
    let unit = match &scene.grid.unit {
        DistanceUnit::Feet => "ft".to_string(),
        DistanceUnit::Meters => "m".to_string(),
        DistanceUnit::Other(u) => u.clone(),
    };
    format!("Door {length} {unit} wide ({cells:.2} cells)")
}

/// Outline of the selected door, if any.
pub fn highlight(s: &State) -> Option<String> {
    let scene = s.document.scene();
    let door = s.selection.door().and_then(|id| scene.door(id))?;
    let (a, b) = door.endpoints(scene.wall(door.wall)?)?;
    Some(fill::path(s, &[a, b], false))
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    ui.on_toggle_selected(action(ui, state, |_, s| {
        if light::toggle_selected(s) {
            return;
        }
        let Some(id) = s.selection.door() else {
            return;
        };
        s.status =
            match doors::edit_door(s.document.editor_mut(), id, |d| d.state = d.state.toggled()) {
                Ok(()) => "Door opened/closed".into(),
                Err(e) => format!("Could not change the door: {e}"),
            };
    }));
}
