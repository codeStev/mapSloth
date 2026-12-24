//! The Select tool: select objects, walls, doors, lights, notes, paths,
//! portals and floor fills; move objects (snapped, with alignment guides);
//! box-select; scale and rotate with the selection's handles; drag wall
//! points, path points, door ends, notes and lights; save the selected
//! objects as a stamp (a prefab, ADR-0034; placed with the Stamp tool).

use std::{fmt, sync::Arc};

use mapsloth_application::{
    arrange, doors, fills, lights, notes, paths, portals,
    ports::PrefabStore,
    prefabs,
    selection::{self, Element, Selection},
    snap::{self, Guide},
    walls,
};
use mapsloth_domain::{
    geometry::{Point, Rect, Transform},
    id::{DoorId, LightId, NoteId, ObjectId, PathId, WallId},
};
use mapsloth_plugin_api::{
    Click, Handled, Panel, PanelEvent, PointerEvent, PointerPhase, Shape, Style, Tool, ToolContext,
    ToolKey, ToolView, Widget,
};

use crate::{
    door, half_cell_point, light::LIGHT_REACH, note::NOTE_REACH, place::WALL_MOUNT_REACH, unit,
    wall::WALL_REACH,
};

/// The largest scale factor that may be typed for an object.
const SCALE_LIMIT: f64 = 20.0;

/// How close (logical pixels) a press must be to grab a transform handle.
const HANDLE_REACH: f64 = 8.0;
/// Distance of the rotation handle above the selection, in logical pixels
/// (where the host draws it).
pub const ROTATE_HANDLE_OFFSET: f64 = 24.0;
/// How close (logical pixels) a press must be to a path point.
const PATH_REACH: f64 = 10.0;

/// What the pointer is doing between press and release.
#[derive(Debug)]
enum Gesture {
    /// A press on an object; moves the selection once dragged.
    Grab {
        click: Click,
        start: Point,
        id: ObjectId,
        /// Bounding box of the selection at the press.
        origin: Rect,
        was_selected: bool,
    },
    /// A press on empty space; a selection box once dragged.
    Box {
        click: Click,
        start: Point,
        additive: bool,
    },
    /// Dragging a corner handle: scales the selection away from `anchor`.
    Scale {
        anchor: Point,
        corner: Point,
        originals: Vec<(ObjectId, Transform)>,
    },
    /// Dragging the rotation handle: rotates the selection around `pivot`.
    Rotate {
        pivot: Point,
        start_angle: f64,
        originals: Vec<(ObjectId, Transform)>,
    },
    /// Dragging a point of the selected wall (and the walls joined there).
    WallVertex { wall: WallId, at: Point },
    /// Dragging a point of the selected path.
    PathPoint { id: PathId, index: usize },
    /// Dragging one end of the selected door along its wall.
    DoorEnd { door: DoorId, end: usize },
    /// A press on a note; moves it once dragged.
    Note { id: NoteId, click: Click },
    /// A press on a light; moves it once dragged.
    Light { id: LightId, click: Click },
    /// A press that only selected something (a portal, door or wall).
    Idle,
}

/// Where the Select tool saves stamps.
#[derive(Clone)]
struct StampStore(Arc<dyn PrefabStore>);

impl fmt::Debug for StampStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("StampStore")
    }
}

/// Selects and edits what is on the map.
#[derive(Debug, Default)]
pub struct SelectTool {
    /// Where the selection is saved as a stamp (`None`: it isn't offered).
    stamps: Option<StampStore>,
    /// The name typed for a new stamp.
    stamp_name: String,
    gesture: Option<Gesture>,
    /// The selection box being dragged.
    rect: Option<Rect>,
    /// Alignment guides while moving.
    guides: Vec<Guide>,
    /// A field of the inspector changes the selected object (one undo
    /// step per drag or typed value).
    editing: bool,
}

/// "3 objects selected" and the like.
fn selection_status(selection: &Selection) -> String {
    match selection.ids().len() {
        0 => "Nothing selected".into(),
        1 => "1 object selected".into(),
        n => format!("{n} objects selected"),
    }
}

/// Selects only the element chosen by `select` (no objects).
fn select_only(cx: &mut ToolContext, select: impl FnOnce(&mut Selection)) {
    cx.selection.clear();
    cx.selection.clear_element();
    select(cx.selection);
}

/// The transform handle under screen point `p`, as the gesture it starts.
fn handle_at(cx: &mut ToolContext, p: Point, world: Point) -> Option<Gesture> {
    let view = cx.view();
    let bounds = snap::bounds(view.scene, view.assets, view.selection.ids())?;
    let (min, max) = (view.to_screen(bounds.min), view.to_screen(bounds.max));
    let near = |q: Point| q.distance(p) <= view.pixels(HANDLE_REACH);
    let originals = selection::transforms_of(view.scene, view.selection);
    let rotate = Point::new((min.x + max.x) / 2.0, min.y - ROTATE_HANDLE_OFFSET);
    if near(rotate) {
        let pivot = Point::new(
            (bounds.min.x + bounds.max.x) / 2.0,
            (bounds.min.y + bounds.max.y) / 2.0,
        );
        cx.editor.begin_transaction("rotate objects");
        return Some(Gesture::Rotate {
            pivot,
            start_angle: (world.y - pivot.y).atan2(world.x - pivot.x).to_degrees(),
            originals,
        });
    }
    let (b, a) = (bounds.min, bounds.max);
    let corners = [
        (b, a, min),
        (
            Point::new(a.x, b.y),
            Point::new(b.x, a.y),
            Point::new(max.x, min.y),
        ),
        (a, b, max),
        (
            Point::new(b.x, a.y),
            Point::new(a.x, b.y),
            Point::new(min.x, max.y),
        ),
    ];
    let (corner, anchor, _) = corners.into_iter().find(|(_, _, q)| near(*q))?;
    cx.editor.begin_transaction("scale objects");
    Some(Gesture::Scale {
        anchor,
        corner,
        originals,
    })
}

impl SelectTool {
    /// A Select tool that saves the selection as a stamp in `store`.
    pub fn saving_stamps_in(store: Arc<dyn PrefabStore>) -> Self {
        Self {
            stamps: Some(StampStore(store)),
            ..Self::default()
        }
    }

    /// Saves the selected objects (and a selected light) as a stamp.
    fn save_stamp(&mut self, cx: &mut ToolContext) {
        let Some(StampStore(store)) = &self.stamps else {
            return;
        };
        let name = self.stamp_name.trim();
        let name = if name.is_empty() { "Stamp" } else { name }.to_string();
        // Only a light the user selected comes along, never ones lying nearby.
        let lights: Vec<LightId> = cx.selection.light().into_iter().collect();
        let Some(prefab) =
            prefabs::capture(cx.editor.scene(), cx.selection, &lights, &name, cx.ids)
        else {
            cx.say("Select the objects for the stamp first");
            return;
        };
        match store.save(&prefab) {
            Ok(_) => {
                self.stamp_name.clear();
                cx.say(format!(
                    "Saved stamp “{name}” ({} objects, {} lights) – pick it in the library's Stamps tab to place it",
                    prefab.objects.len(),
                    prefab.lights.len()
                ));
            }
            Err(e) => cx.say(format!("Could not save the stamp: {e}")),
        }
    }

    /// The selection section's end: saving the selection as a stamp.
    fn stamp_widgets(&self) -> Vec<Widget> {
        if self.stamps.is_none() {
            return Vec::new();
        }
        vec![
            Widget::Caption("Save as a stamp".into()),
            Widget::TextField {
                id: "stamp-name".into(),
                label: String::new(),
                value: self.stamp_name.clone(),
                placeholder: "Stamp name".into(),
                multiline: false,
            },
            Widget::Button {
                id: "stamp-save".into(),
                label: "Save the selection as a stamp".into(),
                enabled: true,
            },
            Widget::Hint(
                "A selected light comes along. Stamps are placed with the Stamp tool.".into(),
            ),
        ]
    }
}

impl SelectTool {
    /// A press: what is under the pointer decides the gesture.
    fn press(&mut self, cx: &mut ToolContext, event: &PointerEvent) -> Gesture {
        let (p, world) = (event.screen, event.world);
        let click = Click::press(p);
        if let Some((door, end)) = door::end_under(&cx.view(), p) {
            cx.editor.begin_transaction("resize door");
            return Gesture::DoorEnd { door, end };
        }
        if let Some(gesture) = handle_at(cx, p, world) {
            return gesture;
        }
        let view = cx.view();
        let scene = view.scene;
        let reach = view.reach(WALL_REACH);
        if let Some(wall) = view.selection.wall()
            && let Some(index) = walls::vertex_at(scene, wall, world, reach)
            && let Some(at) = scene.wall(wall).map(|w| w.points[index])
        {
            cx.editor.begin_transaction("move wall point");
            return Gesture::WallVertex { wall, at };
        }
        if let Some(id) = view.selection.path()
            && let Some(index) = paths::point_at(scene, id, world, view.reach(PATH_REACH))
        {
            cx.editor.begin_transaction("move path point");
            return Gesture::PathPoint { id, index };
        }
        if let Some(id) = notes::note_at(scene, world, view.reach(NOTE_REACH)) {
            select_only(cx, |s| s.set_note(Some(id)));
            cx.say(cx.view().says(
                "Note selected – edit it on the left, drag it, Delete removes",
                "Note selected – edit it in the panel, drag it, Delete removes it",
            ));
            return Gesture::Note { id, click };
        }
        if let Some(id) = portals::portal_at(scene, world) {
            select_only(cx, |s| s.set_portal(Some(id)));
            cx.say(cx.view().says(
                "Portal selected – edit and link it in the panel, Delete removes",
                "Portal selected – edit and link it in the panel, Delete removes it",
            ));
            return Gesture::Idle;
        }
        if let Some(id) = lights::light_at(scene, world, view.reach(LIGHT_REACH)) {
            select_only(cx, |s| s.set_light(Some(id)));
            cx.say(cx.view().says(
                "Light selected – drag it, [ ] resize, O switches, Delete removes",
                "Light selected – drag it; its panel resizes and switches it, Delete removes it",
            ));
            return Gesture::Light { id, click };
        }
        if let Some(id) = doors::door_at(scene, world, reach) {
            select_only(cx, |s| s.set_door(Some(id)));
            cx.say(cx.view().says(
                "Door selected – O opens/closes, Delete removes",
                "Door selected – its panel opens or closes it, Delete removes it",
            ));
            return Gesture::Idle;
        }
        if let Some(id) = walls::wall_at(scene, world, reach) {
            select_only(cx, |s| s.set_wall(Some(id)));
            cx.say(cx.view().says(
                "Wall selected – drag its points, Delete removes it",
                "Wall selected – drag its points, Delete removes it",
            ));
            return Gesture::Idle;
        }
        // The topmost object here, unless one further down is selected:
        // then that one (so it can be dragged, and clicked again to go
        // deeper into the stack).
        let stack = arrange::objects_at(scene, view.assets, world);
        let hit = stack
            .iter()
            .find(|id| view.selection.contains(**id))
            .or(stack.first())
            .copied();
        match hit {
            Some(id) if event.modifiers.shift => {
                cx.selection.toggle(id);
                cx.say(selection_status(cx.selection));
                Gesture::Idle
            }
            Some(id) => {
                cx.selection.clear_element();
                let was_selected = cx.selection.contains(id);
                if !was_selected {
                    cx.selection.set([id]);
                    cx.say(selection_status(cx.selection));
                }
                let view = cx.view();
                let origin = snap::bounds(view.scene, view.assets, view.selection.ids())
                    .unwrap_or(Rect::spanning(world, world));
                Gesture::Grab {
                    click,
                    start: world,
                    id,
                    origin,
                    was_selected,
                }
            }
            None => Gesture::Box {
                click,
                start: world,
                additive: event.modifiers.shift,
            },
        }
    }

    /// Moves the selection so its box (`origin` at the press) follows the
    /// pointer, snapped; a single wall-mounted object hangs on a wall.
    fn move_grabbed(&mut self, cx: &mut ToolContext, start: Point, origin: Rect, e: &PointerEvent) {
        let (dx, dy) = (e.world.x - start.x, e.world.y - start.y);
        let desired = Rect {
            min: Point::new(origin.min.x + dx, origin.min.y + dy),
            max: Point::new(origin.max.x + dx, origin.max.y + dy),
        };
        let view = cx.view();
        let settings = view.snap(e.modifiers);
        let ids = view.selection.ids().to_vec();
        if let [id] = ids[..]
            && let Some(o) = view.scene.object(id)
            && (settings.mode != snap::SnapMode::Off || settings.objects)
            && view.assets.wall_mounted(&o.asset)
        {
            let center = Point::new(
                (desired.min.x + desired.max.x) / 2.0,
                (desired.min.y + desired.max.y) / 2.0,
            );
            let size = o.transform.size(view.assets.base_size(&o.asset));
            let reach = size.y / 2.0 + view.reach(WALL_MOUNT_REACH);
            if let Some((position, rotation)) = walls::hang_on_wall(view.scene, center, size, reach)
            {
                let t = Transform {
                    position,
                    rotation,
                    ..o.transform
                };
                self.guides.clear();
                if let Err(e) = selection::set_transforms(cx.editor, "move objects", vec![(id, t)])
                {
                    cx.say(format!("Could not move: {e}"));
                }
                return;
            }
        }
        let snapped = snap::snap(view.scene, view.assets, &ids, desired, settings);
        let Some(current) = snap::bounds(view.scene, view.assets, &ids) else {
            return;
        };
        self.guides = snapped.guides;
        let delta = Point::new(
            desired.min.x + snapped.delta.x - current.min.x,
            desired.min.y + snapped.delta.y - current.min.y,
        );
        if (delta.x.abs() > 1e-12 || delta.y.abs() > 1e-12)
            && let Err(e) = selection::move_selection(cx.editor, cx.selection, delta)
        {
            cx.say(format!("Could not move: {e}"));
        }
    }

    fn drag(&mut self, cx: &mut ToolContext, e: &PointerEvent) {
        let Some(mut gesture) = self.gesture.take() else {
            return;
        };
        match &mut gesture {
            Gesture::Grab {
                click,
                start,
                origin,
                ..
            } => {
                let was_dragged = click.dragged();
                if click.moved(e.screen) {
                    if !was_dragged {
                        cx.editor.begin_transaction("move objects");
                    }
                    let (start, origin) = (*start, *origin);
                    self.move_grabbed(cx, start, origin, e);
                }
            }
            Gesture::Box { click, start, .. } => {
                if click.moved(e.screen) {
                    self.rect = Some(Rect::spanning(*start, e.world));
                }
            }
            Gesture::Idle => {}
            Gesture::Scale {
                anchor,
                corner,
                originals,
            } => {
                let view = cx.view();
                let w =
                    snap::snap_point_on(view.scene.grid.kind, e.world, view.snap(e.modifiers).mode);
                let factor = |to: f64, from: f64, anchor: f64| {
                    let span = from - anchor;
                    if span.abs() < 1e-9 {
                        1.0
                    } else {
                        ((to - anchor) / span).max(0.05)
                    }
                };
                let mut f = Point::new(
                    factor(w.x, corner.x, anchor.x),
                    factor(w.y, corner.y, anchor.y),
                );
                if e.modifiers.shift {
                    let uniform = f.x.max(f.y);
                    f = Point::new(uniform, uniform);
                }
                let transforms = selection::scaled(originals, *anchor, f);
                let message =
                    match selection::set_transforms(cx.editor, "scale objects", transforms) {
                        Ok(()) => format!("Scale {:.0}% × {:.0}%", f.x * 100.0, f.y * 100.0),
                        Err(e) => format!("Could not scale: {e}"),
                    };
                cx.say(message);
            }
            Gesture::Rotate {
                pivot,
                start_angle,
                originals,
            } => {
                let angle = (e.world.y - pivot.y)
                    .atan2(e.world.x - pivot.x)
                    .to_degrees();
                let mut degrees = angle - *start_angle;
                if e.modifiers.shift {
                    degrees = (degrees / 15.0).round() * 15.0;
                }
                let transforms = selection::rotated(originals, *pivot, degrees);
                let message =
                    match selection::set_transforms(cx.editor, "rotate objects", transforms) {
                        Ok(()) => format!("Rotate {:.0}°", degrees.rem_euclid(360.0)),
                        Err(e) => format!("Could not rotate: {e}"),
                    };
                cx.say(message);
            }
            Gesture::WallVertex { wall, at } => {
                let view = cx.view();
                let mode = view.snap(e.modifiers).mode;
                let reach = view.reach(WALL_REACH);
                let to = walls::snap_wall_point(view.scene, e.world, reach, mode, &[*wall]).point();
                if to != *at {
                    match walls::move_vertex(cx.editor, *at, to) {
                        Ok(()) => *at = to,
                        Err(e) => cx.say(format!("Could not move the wall point: {e}")),
                    }
                }
            }
            Gesture::PathPoint { id, index } => {
                let view = cx.view();
                let to =
                    snap::snap_point_on(view.scene.grid.kind, e.world, view.snap(e.modifiers).mode);
                let index = *index;
                let result = paths::edit_path(cx.editor, *id, |p| {
                    if let Some(q) = p.points.get_mut(index) {
                        *q = to;
                    }
                });
                if let Err(e) = result {
                    cx.say(format!("Could not move the point: {e}"));
                }
            }
            Gesture::DoorEnd { door, end } => {
                let view = cx.view();
                let mode = view.snap(e.modifiers).mode;
                let reach = view.reach(WALL_REACH);
                let to = walls::snap_wall_point(view.scene, e.world, reach, mode, &[]).point();
                if let Err(e) = doors::move_door_end(cx.editor, *door, *end, to) {
                    cx.say(format!("Could not resize the door: {e}"));
                }
            }
            Gesture::Note { id, click } => {
                let was_dragged = click.dragged();
                if click.moved(e.screen) {
                    if !was_dragged {
                        cx.editor.begin_transaction("move note");
                    }
                    let to = half_cell_point(&cx.view(), e.world, e.modifiers);
                    if cx.scene().note(*id).is_some_and(|n| n.position != to)
                        && let Err(e) = notes::edit_note(cx.editor, *id, |n| n.position = to)
                    {
                        cx.say(format!("Could not move the note: {e}"));
                    }
                }
            }
            Gesture::Light { id, click } => {
                let was_dragged = click.dragged();
                if click.moved(e.screen) {
                    if !was_dragged {
                        cx.editor.begin_transaction("move light");
                    }
                    let to = half_cell_point(&cx.view(), e.world, e.modifiers);
                    if cx.scene().light(*id).is_some_and(|l| l.position != to)
                        && let Err(e) = lights::edit_light(cx.editor, *id, |l| l.position = to)
                    {
                        cx.say(format!("Could not move the light: {e}"));
                    }
                }
            }
        }
        self.gesture = Some(gesture);
    }

    fn release(&mut self, cx: &mut ToolContext, e: &PointerEvent) {
        self.guides.clear();
        let rect = self.rect.take();
        let Some(gesture) = self.gesture.take() else {
            return;
        };
        match gesture {
            Gesture::Grab { click, .. } if click.dragged() => {
                cx.editor.commit_transaction();
                let message = format!("Moved – {}", selection_status(cx.selection));
                cx.say(message);
            }
            Gesture::Grab {
                id,
                start,
                was_selected: true,
                ..
            } => {
                // A plain click on the only selected object selects the one
                // under it (round the stack); on one of several, just it.
                let only = cx.selection.ids() == [id];
                let view = cx.view();
                let stack = arrange::objects_at(view.scene, view.assets, start);
                let below = stack
                    .iter()
                    .position(|o| *o == id)
                    .map(|i| stack[(i + 1) % stack.len()])
                    .filter(|next| only && *next != id);
                match below {
                    Some(next) => {
                        cx.selection.set([next]);
                        let n = stack.len();
                        cx.say(if cx.touch {
                            format!("Object below selected ({n} here) – tap again for the next one; Forward and Back arrange it")
                        } else {
                            format!("Object below selected ({n} here) – click again for the next one; PageDown/PageUp move it back/forward")
                        });
                    }
                    None => {
                        cx.selection.set([id]);
                        cx.say(selection_status(cx.selection));
                    }
                }
            }
            Gesture::Grab { .. } => {}
            Gesture::Scale { .. } | Gesture::Rotate { .. } => cx.editor.commit_transaction(),
            Gesture::WallVertex { .. } => {
                cx.editor.commit_transaction();
                cx.say("Wall point moved");
            }
            Gesture::PathPoint { .. } => {
                cx.editor.commit_transaction();
                cx.say("Path point moved");
            }
            Gesture::DoorEnd { door, .. } => {
                cx.editor.commit_transaction();
                let message = door::width_status(cx.scene(), door);
                cx.say(message);
            }
            Gesture::Note { click, .. } | Gesture::Light { click, .. } if click.dragged() => {
                cx.editor.commit_transaction();
                cx.say("Moved");
            }
            Gesture::Note { .. } | Gesture::Light { .. } => {}
            Gesture::Box { additive, .. } => match rect {
                Some(rect) => {
                    let hits = selection::objects_in(cx.scene(), rect);
                    cx.selection.clear_element();
                    if additive {
                        cx.selection.extend(hits);
                    } else {
                        cx.selection.set(hits);
                    }
                    cx.say(selection_status(cx.selection));
                }
                // A click on empty space selects the path or floor fill there.
                None if !additive => {
                    cx.selection.clear();
                    cx.selection.clear_element();
                    let scene = cx.scene();
                    let path = paths::path_at(scene, e.world, 0.0);
                    let fill = path
                        .is_none()
                        .then(|| fills::fill_at(scene, e.world))
                        .flatten();
                    cx.selection.set_path(path);
                    cx.selection.set_fill(fill);
                    let message = if path.is_some() {
                        "Path selected – drag its points, Delete removes it".to_string()
                    } else if fill.is_some() {
                        "Fill selected – Delete removes it".to_string()
                    } else {
                        selection_status(cx.selection)
                    };
                    cx.say(message);
                }
                None => {}
            },
            Gesture::Idle => {}
        }
    }
}

/// Which value of the selected object a field of the inspector sets.
fn with_field(t: Transform, id: &str, value: f64) -> Option<Transform> {
    let mut t = t;
    match id {
        "x" => t.position.x = value,
        "y" => t.position.y = value,
        "turn" => t.rotation = value.rem_euclid(360.0),
        "scale" => {
            // Keeps the object's proportions: both factors change alike.
            let factor = value.clamp(0.01, SCALE_LIMIT) / t.scale.x.abs().max(1e-6);
            t.scale = Point::new(t.scale.x * factor, t.scale.y * factor);
        }
        _ => return None,
    }
    Some(t)
}

impl SelectTool {
    /// Sets a value of the selected object from the inspector.
    fn set_field(&mut self, cx: &mut ToolContext, id: &str, value: f64) {
        let [object] = cx.selection.ids()[..] else {
            return;
        };
        let Some(t) = cx
            .scene()
            .object(object)
            .and_then(|o| with_field(o.transform, id, value))
        else {
            return;
        };
        if !self.editing {
            cx.editor.begin_transaction("change object");
            self.editing = true;
        }
        if let Err(e) = selection::set_transforms(cx.editor, "change object", vec![(object, t)]) {
            cx.say(format!("Could not change the object: {e}"));
        }
    }

    fn finish_field(&mut self, cx: &mut ToolContext) {
        if std::mem::take(&mut self.editing) {
            cx.editor.commit_transaction();
            cx.say("Object changed");
        }
    }
}

impl Tool for SelectTool {
    fn id(&self) -> &str {
        "mapsloth.select"
    }

    fn name(&self) -> &str {
        "Select"
    }

    fn shortcut(&self) -> Option<char> {
        Some('1')
    }

    fn group(&self) -> &str {
        "view"
    }

    fn icon(&self) -> &str {
        "M5 3l14 8-6 2-2 6z"
    }

    fn hint(&self) -> &str {
        "Click objects, walls, doors, lights, notes, paths or floors to select them; drag to move (Ctrl: snapping on/off). Drag on empty space for a box (Shift adds). Corner handles scale (Shift keeps proportions), the round handle rotates (Shift: 15° steps); drag wall or path points to reshape (Ctrl: snapping on/off). Click a selected object again to select the one under it. O opens or closes a selected door and switches a selected light. R / Shift+R rotate, + / − scale, arrows nudge (Shift: finer), PageDown/PageUp one step back/forward (Shift: to the back/front), Ctrl+C/X/V copy, cut, paste, Delete removes, Ctrl+A selects everything."
    }
    fn touch_hint(&self) -> &str {
        "Tap objects, walls, doors, lights, notes, paths or floors to select them; drag to move. Drag on empty space for a box. Corner handles scale, the round handle rotates; drag wall or path points to reshape. Tap a selected object again to select the one under it. The bar over the map duplicates, turns, arranges and deletes the selection."
    }

    fn keeps_objects(&self) -> bool {
        true
    }

    fn keeps(&self, _element: Element) -> bool {
        true
    }

    fn deactivate(&mut self, cx: &mut ToolContext) {
        let editing = std::mem::take(&mut self.editing);
        if (self.gesture.take().is_some() || editing) && cx.editor.in_transaction() {
            cx.editor.commit_transaction();
        }
        self.rect = None;
        self.guides.clear();
    }

    fn key(&mut self, cx: &mut ToolContext, key: ToolKey) -> Handled {
        let open = self.gesture.is_some() && cx.editor.in_transaction();
        if key != ToolKey::Escape || !(open || self.rect.is_some()) {
            return Handled::No;
        }
        self.gesture = None;
        self.rect = None;
        self.guides.clear();
        let message = match cx.editor.rollback_transaction() {
            Ok(()) => "Cancelled".to_string(),
            Err(e) => format!("Could not cancel: {e}"),
        };
        cx.say(message);
        Handled::Yes
    }

    // One selected object: its position, turn and scale as numbers
    // (inspector, ADR-0059); several: how many.
    fn panel(&self, view: &ToolView) -> Panel {
        let scene = view.scene;
        let mut panel = Panel::default();
        match view.selection.ids() {
            [] => {}
            [id] => {
                let Some(o) = scene.object(*id) else {
                    return panel;
                };
                let t = o.transform;
                let length = |id: &str, label: &str, cells: f64, max: f64| Widget::Number {
                    id: id.into(),
                    label: label.into(),
                    min: 0.0,
                    max,
                    limit: max.max(cells) * 2.0,
                    value: cells,
                    scale: scene.grid.cell_size,
                    unit: format!("{} · {cells:.2} cells", unit(scene)),
                };
                panel.select([
                    Widget::Caption("Selected object".into()),
                    length("x", "X (from the left edge)", t.position.x, scene.size.x),
                    length("y", "Y (from the top edge)", t.position.y, scene.size.y),
                    Widget::Number {
                        id: "turn".into(),
                        label: "Turn".into(),
                        min: 0.0,
                        max: 360.0,
                        limit: 360.0,
                        value: t.rotation,
                        scale: 1.0,
                        unit: "°".into(),
                    },
                    Widget::Number {
                        id: "scale".into(),
                        label: "Scale".into(),
                        min: 0.1,
                        max: 4.0,
                        limit: SCALE_LIMIT,
                        value: t.scale.x.abs(),
                        scale: 100.0,
                        unit: "%".into(),
                    },
                ]);
            }
            ids => panel.select([
                Widget::Caption(format!("{} objects selected", ids.len())),
                Widget::Hint(
                    "Drag them, or use the handles and keys to turn and scale them together."
                        .into(),
                ),
            ]),
        }
        if panel.selected_from.is_some() {
            panel.widgets.extend(self.stamp_widgets());
        }
        panel
    }

    fn panel_event(&mut self, cx: &mut ToolContext, event: &PanelEvent) {
        match event {
            PanelEvent::Slider { id, value } => self.set_field(cx, id, *value),
            PanelEvent::SliderDone { .. } => self.finish_field(cx),
            PanelEvent::Text { id, text } if id == "stamp-name" => {
                self.stamp_name = text.clone();
            }
            PanelEvent::TextDone { id, text } if id == "stamp-name" => {
                self.stamp_name = text.clone();
                self.save_stamp(cx);
            }
            PanelEvent::Button { id } if id == "stamp-save" => self.save_stamp(cx),
            _ => {}
        }
    }

    fn pointer(&mut self, cx: &mut ToolContext, event: &PointerEvent) {
        match event.phase {
            PointerPhase::Press => {
                let gesture = self.press(cx, event);
                self.gesture = Some(gesture);
            }
            PointerPhase::Drag => self.drag(cx, event),
            PointerPhase::Release => self.release(cx, event),
            PointerPhase::Hover => {}
        }
    }

    fn overlay(&self, view: &ToolView) -> Vec<Shape> {
        let mut shapes: Vec<Shape> = self
            .guides
            .iter()
            .map(|g| match *g {
                Guide::Vertical(x) => Shape::Guide {
                    vertical: true,
                    at: x,
                },
                Guide::Horizontal(y) => Shape::Guide {
                    vertical: false,
                    at: y,
                },
            })
            .collect();
        if let Some(rect) = self.rect {
            shapes.push(Shape::Rect {
                rect,
                style: Style::Selection,
            });
        }
        if let Some(rect) = snap::bounds(view.scene, view.assets, view.selection.ids()) {
            shapes.push(Shape::Handles { rect });
        }
        shapes
    }
}

#[cfg(test)]
mod tests {
    use mapsloth_application::document::place_object;
    use mapsloth_domain::{id::LayerId, scene::ContentHash};

    use super::*;
    use crate::testing::Harness;

    fn object(h: &mut Harness, x: f64, y: f64) -> ObjectId {
        let asset = ContentHash::parse(&format!("sha256-{}", "a".repeat(64))).unwrap();
        let t = Transform::at(Point::new(x, y));
        place_object(
            &mut h.editor,
            &mut h.ids,
            LayerId(1),
            asset,
            t,
            Default::default(),
        )
        .unwrap()
    }

    #[test]
    fn dragging_an_object_moves_it_snapped_in_one_step() {
        let mut h = Harness::new();
        let mut tool = SelectTool::default();
        let id = object(&mut h, 2.5, 2.5);
        h.drag_from(&mut tool, (2.5, 2.5), (5.2, 2.6));
        assert_eq!(h.selection.ids(), &[id]);
        assert_eq!(
            h.scene().object(id).unwrap().transform.position,
            Point::new(5.5, 2.5)
        );
        assert!(h.editor.undo().unwrap());
        assert_eq!(
            h.scene().object(id).unwrap().transform.position,
            Point::new(2.5, 2.5)
        );
    }

    #[test]
    fn the_inspector_moves_turns_and_scales_the_selected_object_in_one_step() {
        let mut h = Harness::new();
        let mut tool = SelectTool::default();
        let id = object(&mut h, 2.5, 2.5);
        h.selection.set([id]);
        let panel = h.panel(&tool);
        assert_eq!(panel.selected_from, Some(0));
        assert_eq!(panel.widgets.len(), 5);
        for (field, value) in [("x", 3.0), ("x", 4.0), ("turn", 450.0), ("scale", 2.0)] {
            h.panel_event(
                &mut tool,
                PanelEvent::Slider {
                    id: field.into(),
                    value,
                },
            );
        }
        h.panel_event(&mut tool, PanelEvent::SliderDone { id: "x".into() });
        let t = h.scene().object(id).unwrap().transform;
        assert_eq!(t.position, Point::new(4.0, 2.5));
        assert_eq!(t.rotation, 90.0);
        assert_eq!(t.scale, Point::new(2.0, 2.0));
        assert!(h.editor.undo().unwrap());
        assert_eq!(
            h.scene().object(id).unwrap().transform,
            Transform::at(Point::new(2.5, 2.5))
        );
    }

    #[test]
    fn a_box_selects_the_objects_in_it_and_shift_adds() {
        let mut h = Harness::new();
        let mut tool = SelectTool::default();
        let a = object(&mut h, 2.5, 2.5);
        let b = object(&mut h, 8.5, 8.5);
        h.drag_from(&mut tool, (1.0, 1.0), (4.0, 4.0));
        assert_eq!(h.selection.ids(), &[a]);
        h.modifiers.shift = true;
        h.drag_from(&mut tool, (7.0, 7.0), (10.0, 10.0));
        assert_eq!(h.selection.ids(), &[a, b]);
        h.modifiers.shift = false;
        h.click(&mut tool, 15.0, 15.0);
        assert!(h.selection.is_empty(), "a click on nothing deselects");
    }

    #[test]
    fn clicking_the_selected_object_again_selects_the_one_under_it() {
        let mut h = Harness::new();
        let mut tool = SelectTool::default();
        let floor = object(&mut h, 2.5, 2.5);
        let table = object(&mut h, 2.6, 2.5);
        h.click(&mut tool, 2.55, 2.5);
        assert_eq!(h.selection.ids(), &[table], "the topmost first");
        h.click(&mut tool, 2.55, 2.5);
        assert_eq!(h.selection.ids(), &[floor], "then the one under it");
        h.click(&mut tool, 2.55, 2.5);
        assert_eq!(h.selection.ids(), &[table], "round the stack");
    }

    #[test]
    fn deeper_objects_in_a_stack_can_be_reached_and_dragged() {
        let mut h = Harness::new();
        let mut tool = SelectTool::default();
        let bottom = object(&mut h, 2.5, 2.5);
        let middle = object(&mut h, 2.55, 2.5);
        let top = object(&mut h, 2.6, 2.5);
        for expected in [top, middle, bottom, top] {
            h.click(&mut tool, 2.55, 2.5);
            assert_eq!(h.selection.ids(), &[expected]);
        }
        h.click(&mut tool, 2.55, 2.5);
        assert_eq!(h.selection.ids(), &[middle]);
        // Dragging moves the selected one, not the one on top.
        let before = h.scene().object(top).unwrap().transform;
        h.drag_from(&mut tool, (2.55, 2.5), (5.55, 2.5));
        assert_eq!(h.selection.ids(), &[middle]);
        assert!(h.scene().object(middle).unwrap().transform.position.x > 4.0);
        assert_eq!(h.scene().object(top).unwrap().transform, before);
    }

    #[test]
    fn clicking_a_wall_selects_it_and_its_points_drag() {
        let mut h = Harness::new();
        let mut tool = SelectTool::default();
        let wall = h.wall(&[(2.0, 5.0), (8.0, 5.0)]);
        h.click(&mut tool, 5.0, 5.0);
        assert_eq!(h.selection.wall(), Some(wall));
        h.drag_from(&mut tool, (8.0, 5.0), (8.0, 9.0));
        assert_eq!(
            h.scene().wall(wall).unwrap().points[1],
            Point::new(8.0, 9.0)
        );
    }

    #[test]
    fn the_corner_handle_scales_and_escape_cancels() {
        let mut h = Harness::new();
        let mut tool = SelectTool::default();
        let id = object(&mut h, 2.5, 2.5);
        h.selection.set([id]);
        // The bottom-right corner of the 1 × 1 placeholder is at (3, 3).
        let (a, b) = (h.at(3.0, 3.0), h.at(4.0, 4.0));
        h.press(&mut tool, a);
        h.drag(&mut tool, b);
        assert_eq!(
            h.scene().object(id).unwrap().transform.scale,
            Point::new(2.0, 2.0)
        );
        assert_eq!(tool.key(&mut h.cx(), ToolKey::Escape), Handled::Yes);
        h.release(&mut tool, b);
        assert_eq!(
            h.scene().object(id).unwrap().transform.scale,
            Point::new(1.0, 1.0)
        );
    }

    #[test]
    fn the_selection_is_saved_as_a_stamp_from_the_inspector() {
        use mapsloth_application::testing::MemoryPrefabStore;

        let store = MemoryPrefabStore::default();
        let mut h = Harness::new();
        let mut tool = SelectTool::saving_stamps_in(Arc::new(store.clone()));
        let has_save = |tool: &SelectTool, h: &Harness| {
            let panel = h.panel(tool).inspected();
            panel
                .widgets
                .iter()
                .any(|w| matches!(w, Widget::Button { id, .. } if id == "stamp-save"))
        };
        assert!(!has_save(&tool, &h), "nothing selected, nothing to save");
        h.panel_event(
            &mut tool,
            PanelEvent::Button {
                id: "stamp-save".into(),
            },
        );
        assert!(store.list().unwrap().is_empty());
        assert!(h.status.starts_with("Select the objects"), "{}", h.status);

        let a = object(&mut h, 2.5, 2.5);
        let b = object(&mut h, 3.5, 2.5);
        h.selection.set([a, b]);
        assert!(has_save(&tool, &h));
        h.panel_event(
            &mut tool,
            PanelEvent::Text {
                id: "stamp-name".into(),
                text: "Crates".into(),
            },
        );
        h.panel_event(
            &mut tool,
            PanelEvent::Button {
                id: "stamp-save".into(),
            },
        );
        let list = store.list().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "Crates");
        assert_eq!(store.load(&list[0].key).unwrap().objects.len(), 2);
        assert_eq!(h.selection.ids(), &[a, b], "the selection stays");
        // Without a store (e.g. a plugin host without one) it isn't offered.
        assert!(!has_save(&SelectTool::default(), &h));
    }
}

#[cfg(test)]
mod android_tests {
    /// Android draws the rotate handle where this tool looks for it.
    #[test]
    fn android_draws_the_rotate_handle_at_the_same_offset() {
        let overlay = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../android/app/src/main/kotlin/app/mapsloth/ui/MapOverlay.kt"
        );
        let kotlin = std::fs::read_to_string(overlay).expect("the Android overlay");
        let line = format!(
            "const val ROTATE_HANDLE_OFFSET = {}f",
            super::ROTATE_HANDLE_OFFSET
        );
        assert!(kotlin.contains(&line), "MapOverlay.kt should have `{line}`");
    }
}
