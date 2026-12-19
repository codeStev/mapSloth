//! Doors in the Select tool: select them, resize them by their ends,
//! toggle them open (the Door tool is in `mapsloth-tools`).

use mapsloth_application::doors;
use mapsloth_domain::{geometry::Point, id::DoorId};

use crate::{MainWindow, Shared, State, action, fill, light};

/// Forgets a selected door that no longer exists (e.g. after undo).
pub fn retain_selected(s: &mut State) {
    if let Some(id) = s.selection.door()
        && s.session.document().scene().door(id).is_none()
    {
        s.selection.set_door(None);
    }
}

/// Removes the selected door. Returns `false` if none is selected.
pub fn delete_selected(s: &mut State) -> bool {
    let Some(id) = s.selection.take_door() else {
        return false;
    };
    s.status = match doors::remove_door(s.session.document_mut().editor_mut(), id) {
        Ok(()) => "Door deleted".into(),
        Err(e) => format!("Could not delete the door: {e}"),
    };
    true
}

/// The selected door and its two ends in world units.
pub fn selected_ends(s: &State) -> Option<(DoorId, [Point; 2])> {
    let scene = s.session.document().scene();
    let door = s.selection.door().and_then(|id| scene.door(id))?;
    let (a, b) = door.endpoints(scene.wall(door.wall)?)?;
    Some((door.id, [a, b]))
}

/// Outline of the selected door, if any.
pub fn highlight(s: &State) -> Option<String> {
    let scene = s.session.document().scene();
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
        s.status = match doors::edit_door(s.session.document_mut().editor_mut(), id, |d| {
            d.state = d.state.toggled()
        }) {
            Ok(()) => "Door opened/closed".into(),
            Err(e) => format!("Could not change the door: {e}"),
        };
    }));
}
