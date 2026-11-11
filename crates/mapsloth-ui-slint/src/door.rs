//! The Door tool and door editing: click a wall to put a door (or window)
//! into it, select doors, toggle them open, change their kind.

use mapsloth_application::{doors, snap::SnapMode};
use mapsloth_domain::{
    door::{DoorKind, DoorState},
    geometry::Point,
    id::DoorId,
    scene::{DistanceUnit, GridKind},
};

use crate::{MainWindow, Shared, State, action, fill, light, wall::WALL_REACH, with_state};

/// Door kinds in the order of the toolbar menu.
pub const KINDS: [DoorKind; 5] = [
    DoorKind::Door,
    DoorKind::Window,
    DoorKind::Secret,
    DoorKind::Portcullis,
    DoorKind::Gate,
];

fn kind(ui: &MainWindow) -> DoorKind {
    usize::try_from(ui.get_door_kind())
        .ok()
        .and_then(|i| KINDS.get(i).copied())
        .unwrap_or_default()
}

/// A click in the Door tool: a door centered there on the nearest wall.
/// With grid snapping the center goes to the middle of a cell edge, so a
/// one-cell door fills it exactly.
pub fn click(ui: &MainWindow, s: &mut State, screen: Point, ctrl: bool) {
    let world = s.screen_to_world(screen);
    // Clicking a door opens or closes it (to try the light and vision
    // previews); clicking a wall elsewhere adds one.
    let reach = WALL_REACH / s.camera().zoom;
    let hit = doors::door_at(s.document.scene(), world, reach);
    if let Some(id) = hit {
        s.selection.set_door(Some(id));
        s.status =
            match doors::edit_door(s.document.editor_mut(), id, |d| d.state = d.state.toggled()) {
                Ok(()) => match s.document.scene().door(id).map(|d| d.state) {
                    Some(DoorState::Open) => "Door opened – click again to close it".into(),
                    _ => "Door closed – click again to open it".into(),
                },
                Err(e) => format!("Could not change the door: {e}"),
            };
        return;
    }
    // Doors snap to the middle of square cell edges; on other grids they
    // go where the click is.
    let square = s.document.scene().grid.kind == GridKind::Square;
    let mode = if ctrl || !square {
        SnapMode::Off
    } else {
        usize::try_from(ui.get_snap_mode())
            .ok()
            .and_then(|i| SnapMode::ALL.get(i).copied())
            .unwrap_or_default()
    };
    let center = match mode {
        SnapMode::Off => world,
        SnapMode::Cells => Point::new(world.x.floor() + 0.5, world.y.floor() + 0.5),
        SnapMode::HalfCells | SnapMode::Centers => {
            Point::new((world.x * 2.0).round() / 2.0, (world.y * 2.0).round() / 2.0)
        }
    };
    // The snapped center may sit half a cell off the wall; reach that far.
    let reach = WALL_REACH / s.camera().zoom + if mode == SnapMode::Off { 0.0 } else { 0.75 };
    let State {
        services, document, ..
    } = s;
    let placed = doors::place_door(
        document.editor_mut(),
        services.ids.as_mut(),
        // Project from the click itself, then move the center to the snapped spot.
        if mode == SnapMode::Off { world } else { center },
        reach,
        doors::DOOR_WIDTH,
        kind(ui),
    );
    s.status = match placed {
        Ok(Some(id)) => {
            s.selection.set_door(Some(id));
            "Door added – click it to open or close it".into()
        }
        Ok(None) => "Click on a wall to put a door into it".into(),
        Err(e) => format!("Could not add the door: {e}"),
    };
}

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
    ui.on_door_kind_changed(with_state(ui, state, |_, s, index: i32| {
        let (Some(id), Some(kind)) = (
            s.selection.door(),
            usize::try_from(index)
                .ok()
                .and_then(|i| KINDS.get(i).copied()),
        ) else {
            return;
        };
        s.status = match doors::edit_door(s.document.editor_mut(), id, |d| d.kind = kind) {
            Ok(()) => "Door changed".into(),
            Err(e) => format!("Could not change the door: {e}"),
        };
    }));
}
