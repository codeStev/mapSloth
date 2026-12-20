//! Doors in the Select tool: select them, resize them by their ends,
//! toggle them open (the Door tool is in `mapsloth-tools`).

use mapsloth_session::domain::{geometry::Point, id::DoorId};

use mapsloth_session::Intent;

use crate::{MainWindow, Shared, State, action, fill, intents::send};

/// The selected door and its two ends in world units.
pub fn selected_ends(s: &State) -> Option<(DoorId, [Point; 2])> {
    let scene = s.session.document().scene();
    let door = s.session.selection().door().and_then(|id| scene.door(id))?;
    let (a, b) = door.endpoints(scene.wall(door.wall)?)?;
    Some((door.id, [a, b]))
}

/// Outline of the selected door, if any.
pub fn highlight(s: &State) -> Option<String> {
    let scene = s.session.document().scene();
    let door = s.session.selection().door().and_then(|id| scene.door(id))?;
    let (a, b) = door.endpoints(scene.wall(door.wall)?)?;
    Some(fill::path(s, &[a, b], false))
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    ui.on_toggle_selected(action(ui, state, |ui, s| {
        send(ui, s, Intent::ToggleSelected);
    }));
}
