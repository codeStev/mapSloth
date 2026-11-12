//! The Door tool: click a wall to put a door (or window) into it, click a
//! door to open or close it, drag a selected door's ends to resize it.

use mapsloth_application::{
    doors,
    selection::Element,
    snap::SnapMode,
    walls::{self},
};
use mapsloth_domain::{
    door::{DoorKind, DoorState},
    geometry::Point,
    id::DoorId,
    scene::{GridKind, Scene},
};
use mapsloth_plugin_api::{
    Click, Cursor, Handled, Panel, PanelEvent, PointerEvent, PointerPhase, Tool, ToolContext,
    ToolKey, ToolSettings, ToolView, Widget,
};

use crate::unit;

/// How close (logical pixels) a press must be to a wall, door or door end.
pub const WALL_REACH: f64 = 8.0;

/// Door kinds in menu order, with their names.
const KINDS: [(DoorKind, &str); 5] = [
    (DoorKind::Door, "Door"),
    (DoorKind::Window, "Window"),
    (DoorKind::Secret, "Secret door"),
    (DoorKind::Portcullis, "Portcullis"),
    (DoorKind::Gate, "Gate"),
];

/// What the pointer is doing between press and release.
#[derive(Debug)]
enum Gesture {
    /// A press away from the selected door's ends: a click adds or toggles a door.
    Click(Click),
    /// Dragging end 0 or 1 of a door along its wall (inside a "resize
    /// door" transaction).
    End { door: DoorId, end: usize },
}

/// Puts doors into walls, opens and closes them, resizes them.
#[derive(Debug, Default)]
pub struct DoorTool {
    gesture: Option<Gesture>,
    /// Kind of new doors (index into [`KINDS`]).
    kind: usize,
}

/// The two ends of door `id` in grid units.
pub(crate) fn ends(scene: &Scene, id: DoorId) -> Option<[Point; 2]> {
    let door = scene.door(id)?;
    let (a, b) = door.endpoints(scene.wall(door.wall)?)?;
    Some([a, b])
}

/// The end of the selected door under screen point `p`.
pub(crate) fn end_under(view: &ToolView, p: Point) -> Option<(DoorId, usize)> {
    let id = view.selection.door()?;
    ends(view.scene, id)?
        .iter()
        .position(|e| {
            let q = view.to_screen(*e);
            (q.x - p.x).hypot(q.y - p.y) <= WALL_REACH
        })
        .map(|end| (id, end))
}

/// "Door 5 ft wide (1.00 cells)" for door `id`.
pub(crate) fn width_status(scene: &Scene, id: DoorId) -> String {
    let Some([a, b]) = ends(scene, id) else {
        return String::new();
    };
    let cells = (b.x - a.x).hypot(b.y - a.y);
    let length = (cells * scene.grid.cell_size * 10.0).round() / 10.0;
    format!("Door {length} {} wide ({cells:.2} cells)", unit(scene))
}

impl DoorTool {
    /// A click: opens or closes the door there, else puts a door into the
    /// wall there. With grid snapping on a square grid the center goes to
    /// the middle of a cell edge, so a one-cell door fills it exactly.
    fn click(&self, cx: &mut ToolContext, event: &PointerEvent) {
        let world = event.world;
        let reach = cx.view().reach(WALL_REACH);
        if let Some(id) = doors::door_at(cx.scene(), world, reach) {
            cx.selection.clear();
            cx.selection.set_door(Some(id));
            let result = doors::edit_door(cx.editor, id, |d| d.state = d.state.toggled());
            let message = match result {
                Ok(()) => match cx.scene().door(id).map(|d| d.state) {
                    Some(DoorState::Open) => "Door opened – click again to close it".to_string(),
                    _ => "Door closed – click again to open it".to_string(),
                },
                Err(e) => format!("Could not change the door: {e}"),
            };
            cx.say(message);
            return;
        }
        let square = cx.scene().grid.kind == GridKind::Square;
        let mode = if square {
            cx.view().snap(event.modifiers).mode
        } else {
            SnapMode::Off
        };
        let center = match mode {
            SnapMode::Off => world,
            SnapMode::Cells => Point::new(world.x.floor() + 0.5, world.y.floor() + 0.5),
            SnapMode::HalfCells | SnapMode::Centers => {
                Point::new((world.x * 2.0).round() / 2.0, (world.y * 2.0).round() / 2.0)
            }
        };
        // The snapped center may sit half a cell off the wall; reach that far.
        let reach = reach + if mode == SnapMode::Off { 0.0 } else { 0.75 };
        let kind = KINDS.get(self.kind).map_or_else(Default::default, |k| k.0);
        let placed = doors::place_door(cx.editor, cx.ids, center, reach, doors::DOOR_WIDTH, kind);
        let message = match placed {
            Ok(Some(id)) => {
                cx.selection.clear();
                cx.selection.set_door(Some(id));
                "Door added – click it to open or close it".to_string()
            }
            Ok(None) => "Click on a wall to put a door into it".to_string(),
            Err(e) => format!("Could not add the door: {e}"),
        };
        cx.say(message);
    }

    fn change_kind(&mut self, cx: &mut ToolContext, index: usize) {
        let Some(&(kind, _)) = KINDS.get(index) else {
            return;
        };
        match cx.selection.door() {
            Some(id) => {
                let result = doors::edit_door(cx.editor, id, |d| d.kind = kind);
                cx.say(match result {
                    Ok(()) => "Door changed".to_string(),
                    Err(e) => format!("Could not change the door: {e}"),
                });
            }
            None => self.kind = index,
        }
    }
}

impl Tool for DoorTool {
    fn id(&self) -> &str {
        "mapsloth.door"
    }

    fn name(&self) -> &str {
        "Door"
    }

    fn shortcut(&self) -> Option<char> {
        Some('6')
    }

    fn hint(&self) -> &str {
        "Click a wall to add a door, snapped to the cell edge (Ctrl: where you click). Click a door to open or close it; drag a selected door's end dots to resize it (Ctrl: snapping on/off)."
    }

    fn cursor(&self) -> Cursor {
        Cursor::Crosshair
    }

    fn inspects(&self, element: Element) -> bool {
        matches!(element, Element::Door(_))
    }

    fn deactivate(&mut self, cx: &mut ToolContext) {
        if let Some(Gesture::End { .. }) = self.gesture.take() {
            cx.editor.commit_transaction();
        }
    }

    fn key(&mut self, cx: &mut ToolContext, key: ToolKey) -> Handled {
        if key != ToolKey::Escape || !matches!(self.gesture, Some(Gesture::End { .. })) {
            return Handled::No;
        }
        self.gesture = None;
        let message = match cx.editor.rollback_transaction() {
            Ok(()) => "Cancelled".to_string(),
            Err(e) => format!("Could not cancel: {e}"),
        };
        cx.say(message);
        Handled::Yes
    }

    fn pointer(&mut self, cx: &mut ToolContext, event: &PointerEvent) {
        match event.phase {
            PointerPhase::Press => {
                self.gesture = Some(match end_under(&cx.view(), event.screen) {
                    Some((door, end)) => {
                        cx.editor.begin_transaction("resize door");
                        Gesture::End { door, end }
                    }
                    None => Gesture::Click(Click::press(event.screen)),
                });
            }
            PointerPhase::Drag => match &mut self.gesture {
                Some(Gesture::Click(click)) => {
                    click.moved(event.screen);
                }
                Some(Gesture::End { door, end }) => {
                    let (door, end) = (*door, *end);
                    let view = cx.view();
                    let mode = view.snap(event.modifiers).mode;
                    let reach = view.reach(WALL_REACH);
                    let to =
                        walls::snap_wall_point(view.scene, event.world, reach, mode, &[]).point();
                    if let Err(e) = doors::move_door_end(cx.editor, door, end, to) {
                        cx.say(format!("Could not resize the door: {e}"));
                    }
                }
                None => {}
            },
            PointerPhase::Release => match self.gesture.take() {
                Some(Gesture::Click(click)) if !click.dragged() => self.click(cx, event),
                Some(Gesture::End { door, .. }) => {
                    cx.editor.commit_transaction();
                    let message = width_status(cx.scene(), door);
                    cx.say(message);
                }
                _ => {}
            },
            PointerPhase::Hover => {}
        }
    }

    fn panel(&self, view: &ToolView) -> Panel {
        let selected = view.selection.door().and_then(|id| view.scene.door(id));
        let index = selected
            .and_then(|d| KINDS.iter().position(|k| k.0 == d.kind))
            .unwrap_or(self.kind);
        Panel {
            widgets: vec![
                Widget::Caption(
                    if selected.is_some() {
                        "Selected door"
                    } else {
                        "New doors"
                    }
                    .into(),
                ),
                Widget::Menu {
                    id: "kind".into(),
                    options: KINDS.iter().map(|k| k.1.to_string()).collect(),
                    selected: index,
                },
            ],
        }
    }

    fn panel_event(&mut self, cx: &mut ToolContext, event: &PanelEvent) {
        if let PanelEvent::Menu { id, index } = event
            && id == "kind"
        {
            self.change_kind(cx, *index);
        }
    }

    fn settings(&self) -> ToolSettings {
        [("kind".to_string(), self.kind.to_string())].into()
    }

    fn restore(&mut self, settings: &ToolSettings) {
        if let Some(kind) = settings
            .get("kind")
            .and_then(|k| k.parse::<usize>().ok())
            .filter(|k| *k < KINDS.len())
        {
            self.kind = kind;
        }
    }
}

#[cfg(test)]
mod tests {
    use mapsloth_domain::door::DoorKind;

    use super::*;
    use crate::testing::Harness;

    fn only_door(h: &Harness) -> DoorId {
        let mut doors = h.scene().level_doors();
        let d = doors.next().expect("a door");
        assert!(doors.next().is_none(), "only one door");
        d.id
    }

    #[test]
    fn a_click_on_a_wall_puts_a_door_of_the_chosen_kind_into_it() {
        let mut h = Harness::new();
        h.wall(&[(2.0, 5.0), (10.0, 5.0)]);
        let mut tool = DoorTool::default();
        h.panel_event(
            &mut tool,
            PanelEvent::Menu {
                id: "kind".into(),
                index: 1,
            },
        );
        h.click(&mut tool, 4.3, 5.1);
        let id = only_door(&h);
        let door = h.scene().door(id).unwrap();
        assert_eq!(door.kind, DoorKind::Window);
        let [a, b] = ends(h.scene(), id).unwrap();
        assert_eq!(
            (a, b),
            (Point::new(4.0, 5.0), Point::new(5.0, 5.0)),
            "one cell edge"
        );
        assert_eq!(h.selection.door(), Some(id));
    }

    #[test]
    fn clicking_a_door_opens_and_closes_it() {
        let mut h = Harness::new();
        h.wall(&[(2.0, 5.0), (10.0, 5.0)]);
        let mut tool = DoorTool::default();
        h.click(&mut tool, 4.5, 5.0);
        let id = only_door(&h);
        h.click(&mut tool, 4.5, 5.0);
        assert_eq!(h.scene().door(id).unwrap().state, DoorState::Open);
        h.click(&mut tool, 4.5, 5.0);
        assert_eq!(h.scene().door(id).unwrap().state, DoorState::Closed);
    }

    #[test]
    fn dragging_a_selected_doors_end_resizes_it_in_one_undo_step() {
        let mut h = Harness::new();
        h.wall(&[(2.0, 5.0), (10.0, 5.0)]);
        let mut tool = DoorTool::default();
        h.click(&mut tool, 4.5, 5.0);
        let id = only_door(&h);
        h.drag_from(&mut tool, (5.0, 5.0), (7.0, 5.0));
        assert_eq!(ends(h.scene(), id).unwrap()[1], Point::new(7.0, 5.0));
        assert!(h.status.starts_with("Door 15 ft wide"), "{}", h.status);
        assert!(h.editor.undo().unwrap());
        assert_eq!(ends(h.scene(), id).unwrap()[1], Point::new(5.0, 5.0));
    }

    #[test]
    fn the_new_door_kind_is_kept_between_sessions() {
        let mut tool = DoorTool {
            kind: 3,
            ..DoorTool::default()
        };
        let mut restored = DoorTool::default();
        restored.restore(&tool.settings());
        assert_eq!(restored.kind, 3);
        tool.restore(&[("kind".to_string(), "99".to_string())].into());
        assert_eq!(tool.kind, 3, "out of range is ignored");
    }
}
