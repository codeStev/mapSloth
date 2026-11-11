//! Mouse input on the map: pan, place, select, move, box-select, transform
//! handles, snapping, and drag-and-drop from the asset browser.

use mapsloth_application::{
    doors, fills, lights, notes, paths, portals,
    ports::AssetLookup,
    selection,
    snap::{self, Guide, SnapMode, SnapSettings},
    walls,
};
use mapsloth_domain::{
    color::Appearance,
    geometry::{Point, Rect, Transform},
    id::{DoorId, LightId, NoteId, ObjectId, PathId, WallId},
    scene::ContentHash,
};
use slint::{SharedString, platform::PointerEventButton};

use crate::{
    MainWindow, Shared, State, Tool, door, fill, layers, light, liquid, note, path, portal, stamp,
    terrain, wall, with_state,
};

/// A press that moves more than this many logical pixels is a drag.
const CLICK_SLOP: f64 = 4.0;
/// How close (logical pixels) a press must be to grab a transform handle.
const HANDLE_REACH: f64 = 8.0;
/// Distance of the rotation handle above the selection, in logical pixels.
pub const ROTATE_HANDLE_OFFSET: f64 = 24.0;
/// How far (logical pixels) beyond its back edge a wall-mounted object
/// looks for a wall to hang on.
const WALL_MOUNT_REACH: f64 = 24.0;
/// How close (logical pixels) other objects' edges attract.
const SNAP_REACH: f64 = 10.0;

/// What the mouse is doing between press and release.
pub enum Gesture {
    None,
    /// Right/middle button, or left in the Pan tool.
    Pan {
        start: Point,
        last: Point,
        active: bool,
    },
    /// Left press in the Place tool; places on release unless dragged.
    Place {
        start: Point,
        dragged: bool,
    },
    /// Left press on an object in the Select tool; moves the selection once dragged.
    Grab {
        start: Point,
        id: ObjectId,
        /// Bounding box of the selection at the press.
        origin: Rect,
        was_selected: bool,
        moving: bool,
    },
    /// Left press in the Wall tool; adds a point on release unless dragged.
    WallClick {
        start: Point,
        dragged: bool,
    },
    /// Left press in the Portal tool: an area once dragged.
    PortalDrag {
        start: Point,
        active: bool,
    },
    /// Left press in the Path tool; adds a point on release unless dragged.
    PathClick {
        start: Point,
        dragged: bool,
    },
    /// Left press in the Stamp tool; stamps on release unless dragged.
    StampClick {
        start: Point,
        dragged: bool,
    },
    /// Dragging a point of the selected path.
    PathPoint {
        id: PathId,
        index: usize,
    },
    /// Painting liquid (an open "paint liquid" transaction).
    Liquid(Box<liquid::Stroke>),
    /// Scattering (an open "scatter" transaction); `last` = last dab.
    Scatter {
        last: Point,
    },
    /// Painting terrain (an open "paint terrain" transaction).
    Paint {
        last: Point,
        shift: bool,
    },
    /// Left press in the Note tool; adds a note on release unless dragged.
    NoteClick {
        start: Point,
        dragged: bool,
    },
    /// Dragging a note marker (inside a transaction once moved).
    NoteDrag {
        id: NoteId,
        start: Point,
        moving: bool,
    },
    /// Left press in the Light tool; places a light on release unless dragged.
    LightClick {
        start: Point,
        dragged: bool,
    },
    /// Dragging a light (inside a transaction once moved).
    LightDrag {
        id: LightId,
        start: Point,
        moving: bool,
    },
    /// Left press in the Door tool; puts a door into a wall on release.
    DoorClick {
        start: Point,
        dragged: bool,
    },
    /// Dragging one end (0 or 1) of the selected door along its wall.
    DoorEnd {
        door: DoorId,
        end: usize,
    },
    /// Dragging a point of the selected wall (and the walls joined there).
    WallVertex {
        wall: WallId,
        at: Point,
    },
    /// Left press in the Fill tool: a rectangle once dragged, else a polygon point.
    FillRect {
        start: Point,
        active: bool,
    },
    /// Left press on empty space in the Select tool; a selection box once dragged.
    Box {
        start: Point,
        additive: bool,
        active: bool,
    },
    /// Dragging a corner handle: scales the selection away from `anchor`.
    Scale {
        anchor: Point,
        /// The grabbed corner at the press (world).
        corner: Point,
        originals: Vec<(ObjectId, Transform)>,
    },
    /// Dragging the rotation handle: rotates the selection around `pivot`.
    Rotate {
        pivot: Point,
        /// Angle of the press around the pivot, in degrees.
        start_angle: f64,
        originals: Vec<(ObjectId, Transform)>,
    },
    /// Dragging an asset from the browser; `placed` is the preview object
    /// while the cursor is over the map (inside an open transaction).
    DropAsset {
        asset: ContentHash,
        placed: Option<ObjectId>,
        cancelled: bool,
    },
}

fn beyond_slop(a: Point, b: Point) -> bool {
    (a.x - b.x).hypot(a.y - b.y) > CLICK_SLOP
}

/// Modifier keys of a pointer event.
#[derive(Clone, Copy)]
struct Keys {
    shift: bool,
    /// Held Ctrl turns snapping off.
    ctrl: bool,
}

impl State {
    pub fn world_to_screen(&mut self, p: Point) -> Point {
        let size = self.map_size;
        self.camera().world_to_screen(p, size)
    }

    /// Snap settings from the toolbar; Ctrl turns snapping off.
    fn snap_settings(&mut self, ui: &MainWindow, keys: Keys) -> SnapSettings {
        if keys.ctrl {
            return SnapSettings {
                mode: SnapMode::Off,
                objects: false,
                threshold: 0.0,
            };
        }
        let mode = usize::try_from(ui.get_snap_mode())
            .ok()
            .and_then(|i| SnapMode::ALL.get(i).copied())
            .unwrap_or_default();
        SnapSettings {
            mode,
            objects: ui.get_snap_objects(),
            threshold: SNAP_REACH / self.camera().zoom,
        }
    }

    /// Snaps a box being dragged and shows the alignment guides.
    fn snap_box(&mut self, ui: &MainWindow, moving: &[ObjectId], rect: Rect, keys: Keys) -> Point {
        let settings = self.snap_settings(ui, keys);
        let snapped = snap::snap(
            self.document.scene(),
            self.assets.as_ref(),
            moving,
            rect,
            settings,
        );
        self.show_guides(ui, &snapped.guides);
        snapped.delta
    }

    fn show_guides(&mut self, ui: &MainWindow, guides: &[Guide]) {
        ui.set_guide_v_visible(false);
        ui.set_guide_h_visible(false);
        for guide in guides {
            match *guide {
                Guide::Vertical(x) => {
                    ui.set_guide_v(self.world_to_screen(Point::new(x, 0.0)).x as f32);
                    ui.set_guide_v_visible(true);
                }
                Guide::Horizontal(y) => {
                    ui.set_guide_h(self.world_to_screen(Point::new(0.0, y)).y as f32);
                    ui.set_guide_h_visible(true);
                }
            }
        }
    }

    /// Where a new `asset` goes when dropped at `world`: centered there,
    /// then snapped.
    fn drop_position(
        &mut self,
        ui: &MainWindow,
        asset: &ContentHash,
        world: Point,
        exclude: &[ObjectId],
        keys: Keys,
    ) -> Transform {
        let size = self.assets.base_size(asset);
        if let Some((position, rotation)) = self.hang(ui, asset, world, size, keys) {
            self.show_guides(ui, &[]);
            return Transform {
                rotation,
                ..Transform::at(position)
            };
        }
        let rect = Rect::spanning(
            Point::new(world.x - size.x / 2.0, world.y - size.y / 2.0),
            Point::new(world.x + size.x / 2.0, world.y + size.y / 2.0),
        );
        let delta = self.snap_box(ui, exclude, rect, keys);
        Transform::at(Point::new(world.x + delta.x, world.y + delta.y))
    }

    /// Where a wall-mounted `asset` of `size` (scaled) near `center` hangs
    /// on a wall, if snapping is on and a wall is close: position, rotation.
    fn hang(
        &mut self,
        ui: &MainWindow,
        asset: &ContentHash,
        center: Point,
        size: Point,
        keys: Keys,
    ) -> Option<(Point, f64)> {
        let settings = self.snap_settings(ui, keys);
        let snapping = settings.mode != SnapMode::Off || settings.objects;
        if !snapping || !self.assets.wall_mounted(asset) {
            return None;
        }
        let reach = size.y / 2.0 + WALL_MOUNT_REACH / self.camera().zoom;
        walls::hang_on_wall(self.document.scene(), center, size, reach)
    }

    /// Bounding box of the selection in world units.
    pub fn selection_bounds(&self) -> Option<Rect> {
        snap::bounds(
            self.document.scene(),
            self.assets.as_ref(),
            self.selection.ids(),
        )
    }

    /// Appearance of a new object of `asset`: the current color if it's colorable.
    /// The palette color applied to a new object of `asset`: its red mask
    /// for colorable assets, a tint for grey textures meant to be tinted.
    pub fn new_appearance(&self, asset: &ContentHash) -> Appearance {
        Appearance {
            mask_color: self.color.filter(|_| self.assets.colorable(asset)),
            tint: self.color.filter(|_| self.assets.tintable(asset)),
        }
    }
}

/// The handle under screen point `p`, if the selection has handles.
fn handle_at(s: &mut State, p: Point) -> Option<Gesture> {
    let bounds = s.selection_bounds()?;
    let (min, max) = (s.world_to_screen(bounds.min), s.world_to_screen(bounds.max));
    let near = |q: Point| (q.x - p.x).hypot(q.y - p.y) <= HANDLE_REACH;
    let rotate = Point::new((min.x + max.x) / 2.0, min.y - ROTATE_HANDLE_OFFSET);
    let originals = selection::transforms_of(s.document.scene(), &s.selection);
    if near(rotate) {
        let pivot = Point::new(
            (bounds.min.x + bounds.max.x) / 2.0,
            (bounds.min.y + bounds.max.y) / 2.0,
        );
        let w = s.screen_to_world(p);
        s.document.editor_mut().begin_transaction("rotate objects");
        return Some(Gesture::Rotate {
            pivot,
            start_angle: (w.y - pivot.y).atan2(w.x - pivot.x).to_degrees(),
            originals,
        });
    }
    let corners = [
        (bounds.min, bounds.max, min),
        (
            Point::new(bounds.max.x, bounds.min.y),
            Point::new(bounds.min.x, bounds.max.y),
            Point::new(max.x, min.y),
        ),
        (bounds.max, bounds.min, max),
        (
            Point::new(bounds.min.x, bounds.max.y),
            Point::new(bounds.max.x, bounds.min.y),
            Point::new(min.x, max.y),
        ),
    ];
    let (corner, anchor, _) = corners.into_iter().find(|(_, _, screen)| near(*screen))?;
    s.document.editor_mut().begin_transaction("scale objects");
    Some(Gesture::Scale {
        anchor,
        corner,
        originals,
    })
}

fn press(ui: &MainWindow, s: &mut State, button: PointerEventButton, p: Point, keys: Keys) {
    note::finish_typing(s);
    let tool = ui.get_tool();
    if button == PointerEventButton::Left
        && matches!(tool, Tool::Select | Tool::Door)
        && let Some((door, end)) = door::end_under(s, p)
    {
        s.document.editor_mut().begin_transaction("resize door");
        s.gesture = Gesture::DoorEnd { door, end };
        return;
    }
    s.gesture = match (button, tool) {
        (PointerEventButton::Left, Tool::Place) => Gesture::Place {
            start: p,
            dragged: false,
        },
        (PointerEventButton::Left, Tool::Stamp) => Gesture::StampClick {
            start: p,
            dragged: false,
        },
        (PointerEventButton::Left, Tool::Portal) => Gesture::PortalDrag {
            start: p,
            active: false,
        },
        (PointerEventButton::Left, Tool::Path) => Gesture::PathClick {
            start: p,
            dragged: false,
        },
        (PointerEventButton::Left, Tool::Liquid) => {
            let world = s.screen_to_world(p);
            Gesture::Liquid(Box::new(liquid::start(ui, s, world, keys.shift)))
        }
        (PointerEventButton::Left, Tool::Scatter) => {
            let world = s.screen_to_world(p);
            s.document.editor_mut().begin_transaction("scatter");
            layers::scatter_at(ui, s, world);
            Gesture::Scatter { last: world }
        }
        (PointerEventButton::Left, Tool::Terrain) => {
            let world = s.screen_to_world(p);
            terrain::start_stroke(ui, s, world, keys.shift);
            Gesture::Paint {
                last: world,
                shift: keys.shift,
            }
        }
        (PointerEventButton::Left, Tool::Note) => Gesture::NoteClick {
            start: p,
            dragged: false,
        },
        (PointerEventButton::Left, Tool::Light) => Gesture::LightClick {
            start: p,
            dragged: false,
        },
        (PointerEventButton::Left, Tool::Door) => Gesture::DoorClick {
            start: p,
            dragged: false,
        },
        (PointerEventButton::Left, Tool::Wall) => Gesture::WallClick {
            start: p,
            dragged: false,
        },
        (PointerEventButton::Left, Tool::Fill) => Gesture::FillRect {
            start: p,
            active: false,
        },
        (PointerEventButton::Left, Tool::Select) => {
            if let Some(gesture) = handle_at(s, p) {
                s.gesture = gesture;
                return;
            }
            let world = s.screen_to_world(p);
            let reach = wall::WALL_REACH / s.camera().zoom;
            if let Some(id) = s.selection.wall()
                && let Some(index) = walls::vertex_at(s.document.scene(), id, world, reach)
                && let Some(at) = s.document.scene().wall(id).map(|w| w.points[index])
            {
                s.document.editor_mut().begin_transaction("move wall point");
                s.gesture = Gesture::WallVertex { wall: id, at };
                return;
            }
            if let Some((id, index)) = path::point_under(s, p) {
                s.document.editor_mut().begin_transaction("move path point");
                s.gesture = Gesture::PathPoint { id, index };
                return;
            }
            let note_reach = note::NOTE_REACH / s.camera().zoom;
            if let Some(id) = notes::note_at(s.document.scene(), world, note_reach) {
                s.selection.clear();
                s.selection.set_fill(None);
                s.selection.set_wall(None);
                s.selection.set_door(None);
                s.selection.set_light(None);
                s.selection.set_note(Some(id));
                s.status = "Note selected – edit it on the right, drag it, Delete removes".into();
                s.gesture = Gesture::NoteDrag {
                    id,
                    start: p,
                    moving: false,
                };
                return;
            }
            if let Some(id) = portals::portal_at(s.document.scene(), world) {
                s.selection.clear();
                s.selection.set_fill(None);
                s.selection.set_wall(None);
                s.selection.set_door(None);
                s.selection.set_light(None);
                s.selection.set_note(None);
                s.selection.set_path(None);
                s.selection.set_portal(Some(id));
                s.status = "Portal selected – edit and link it in the panel, Delete removes".into();
                s.gesture = Gesture::None;
                return;
            }
            let light_reach = light::LIGHT_REACH / s.camera().zoom;
            if let Some(id) = lights::light_at(s.document.scene(), world, light_reach) {
                s.selection.clear();
                s.selection.set_fill(None);
                s.selection.set_wall(None);
                s.selection.set_door(None);
                s.selection.set_light(Some(id));
                s.status =
                    "Light selected – drag it, [ ] resize, O switches, Delete removes".into();
                s.gesture = Gesture::LightDrag {
                    id,
                    start: p,
                    moving: false,
                };
                return;
            }
            if let Some(id) = doors::door_at(s.document.scene(), world, reach) {
                s.selection.clear();
                s.selection.set_fill(None);
                s.selection.set_wall(None);
                s.selection.set_light(None);
                s.selection.set_note(None);
                s.selection.set_path(None);
                s.selection.set_portal(None);
                s.selection.set_door(Some(id));
                if let Some(kind) = s.document.scene().door(id).map(|d| d.kind)
                    && let Some(i) = door::KINDS.iter().position(|k| *k == kind)
                {
                    ui.set_door_kind(i as i32);
                }
                s.status = "Door selected – O opens/closes, Delete removes".into();
                s.gesture = Gesture::None;
                return;
            }
            if let Some(id) = walls::wall_at(s.document.scene(), world, reach) {
                s.selection.clear();
                s.selection.set_fill(None);
                s.selection.set_door(None);
                s.selection.set_light(None);
                s.selection.set_note(None);
                s.selection.set_path(None);
                s.selection.set_portal(None);
                s.selection.set_wall(Some(id));
                if let Some(blocks) = s.document.scene().wall(id).map(|w| w.blocks)
                    && let Some(i) = wall::PRESETS.iter().position(|b| *b == blocks)
                {
                    ui.set_wall_preset(i as i32);
                }
                s.status = "Wall selected – drag its points, Delete removes it".into();
                s.gesture = Gesture::None;
                return;
            }
            match selection::hit_test(s.document.scene(), s.assets.as_ref(), world) {
                Some(id) if keys.shift => {
                    s.selection.toggle(id);
                    s.status = s.selection_status();
                    Gesture::None
                }
                Some(id) => {
                    s.selection.set_fill(None);
                    s.selection.set_wall(None);
                    s.selection.set_door(None);
                    s.selection.set_light(None);
                    s.selection.set_note(None);
                    s.selection.set_path(None);
                    s.selection.set_portal(None);
                    let was_selected = s.selection.contains(id);
                    if !was_selected {
                        s.selection.set([id]);
                        s.status = s.selection_status();
                    }
                    let origin = s.selection_bounds().unwrap_or(Rect::spanning(world, world));
                    Gesture::Grab {
                        start: p,
                        id,
                        origin,
                        was_selected,
                        moving: false,
                    }
                }
                None => Gesture::Box {
                    start: p,
                    additive: keys.shift,
                    active: false,
                },
            }
        }
        (PointerEventButton::Left | PointerEventButton::Right | PointerEventButton::Middle, _) => {
            Gesture::Pan {
                start: p,
                last: p,
                active: false,
            }
        }
        _ => Gesture::None,
    };
}

fn drag(ui: &MainWindow, s: &mut State, p: Point, keys: Keys) {
    let mut gesture = std::mem::replace(&mut s.gesture, Gesture::None);
    match &mut gesture {
        Gesture::Pan {
            start,
            last,
            active,
        } => {
            *active |= beyond_slop(*start, p);
            if *active {
                let (dx, dy) = (p.x - last.x, p.y - last.y);
                *last = p;
                s.camera().pan_by(dx, dy);
            }
        }
        Gesture::Place { start, dragged } => *dragged |= beyond_slop(*start, p),
        Gesture::Grab {
            start,
            origin,
            moving,
            ..
        } => {
            if !*moving && beyond_slop(*start, p) {
                *moving = true;
                s.document.editor_mut().begin_transaction("move objects");
            }
            if *moving {
                move_grabbed(ui, s, *start, *origin, p, keys);
            }
        }
        Gesture::PathClick { start, dragged } | Gesture::StampClick { start, dragged } => {
            *dragged |= beyond_slop(*start, p)
        }
        Gesture::PortalDrag { start, active } => {
            *active |= beyond_slop(*start, p);
            if *active {
                fill::show_rect(ui, s, *start, p, keys.ctrl);
            }
        }
        Gesture::PathPoint { id, index } => path::drag_point(ui, s, *id, *index, p, keys.ctrl),
        Gesture::Liquid(stroke) => {
            let world = s.screen_to_world(p);
            liquid::continue_to(ui, s, stroke, world);
        }
        Gesture::Scatter { last } => {
            let world = s.screen_to_world(p);
            // A new dab every half cell of movement.
            if (world.x - last.x).hypot(world.y - last.y) >= 0.5 {
                *last = world;
                layers::scatter_at(ui, s, world);
            }
        }
        Gesture::Paint { last, shift } => {
            let world = s.screen_to_world(p);
            terrain::continue_stroke(ui, s, *last, world, *shift);
            *last = world;
        }
        Gesture::NoteDrag { id, start, moving } => {
            if !*moving && beyond_slop(*start, p) {
                *moving = true;
                s.document.editor_mut().begin_transaction("move note");
            }
            if *moving {
                let to = s.light_point(ui, p, keys.ctrl);
                note::drag_to(s, *id, to);
            }
        }
        Gesture::LightDrag { id, start, moving } => {
            if !*moving && beyond_slop(*start, p) {
                *moving = true;
                s.document.editor_mut().begin_transaction("move light");
            }
            if *moving {
                let to = s.light_point(ui, p, keys.ctrl);
                light::drag_to(s, *id, to);
            }
        }
        Gesture::WallClick { start, dragged }
        | Gesture::DoorClick { start, dragged }
        | Gesture::LightClick { start, dragged }
        | Gesture::NoteClick { start, dragged } => *dragged |= beyond_slop(*start, p),
        Gesture::DoorEnd { door, end } => {
            let to = s.wall_snap(ui, p, keys.ctrl, &[]).point();
            if let Err(e) = doors::move_door_end(s.document.editor_mut(), *door, *end, to) {
                s.status = format!("Could not resize the door: {e}");
            }
        }
        Gesture::WallVertex { wall, at } => {
            let snap = s.wall_snap(ui, p, keys.ctrl, &[*wall]);
            let to = snap.point();
            if to != *at {
                match walls::move_vertex(s.document.editor_mut(), *at, to) {
                    Ok(()) => *at = to,
                    Err(e) => s.status = format!("Could not move the wall point: {e}"),
                }
            }
        }
        Gesture::FillRect { start, active } => {
            *active |= beyond_slop(*start, p);
            if *active {
                fill::show_rect(ui, s, *start, p, keys.ctrl);
            }
        }
        Gesture::Box { start, active, .. } => {
            *active |= beyond_slop(*start, p);
            if *active {
                let rect = Rect::spanning(*start, p);
                ui.set_box_x(rect.min.x as f32);
                ui.set_box_y(rect.min.y as f32);
                ui.set_box_width((rect.max.x - rect.min.x) as f32);
                ui.set_box_height((rect.max.y - rect.min.y) as f32);
                ui.set_box_visible(true);
            }
        }
        Gesture::Scale {
            anchor,
            corner,
            originals,
        } => {
            let mut w = s.screen_to_world(p);
            let settings = s.snap_settings(ui, keys);
            w = snap::snap_point_on(s.document.scene().grid.kind, w, settings.mode);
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
            if keys.shift {
                let uniform = f.x.max(f.y);
                f = Point::new(uniform, uniform);
            }
            let transforms = selection::scaled(originals, *anchor, f);
            if let Err(e) =
                selection::set_transforms(s.document.editor_mut(), "scale objects", transforms)
            {
                s.status = format!("Could not scale: {e}");
            } else {
                s.status = format!("Scale {:.0}% × {:.0}%", f.x * 100.0, f.y * 100.0);
            }
        }
        Gesture::Rotate {
            pivot,
            start_angle,
            originals,
        } => {
            let w = s.screen_to_world(p);
            let angle = (w.y - pivot.y).atan2(w.x - pivot.x).to_degrees();
            let mut degrees = angle - *start_angle;
            if keys.shift {
                degrees = (degrees / 15.0).round() * 15.0;
            }
            let transforms = selection::rotated(originals, *pivot, degrees);
            if let Err(e) =
                selection::set_transforms(s.document.editor_mut(), "rotate objects", transforms)
            {
                s.status = format!("Could not rotate: {e}");
            } else {
                s.status = format!("Rotate {:.0}°", degrees.rem_euclid(360.0));
            }
        }
        Gesture::DropAsset { .. } | Gesture::None => {}
    }
    s.gesture = gesture;
}

/// Moves the selection so its bounding box (`origin` at the press) follows
/// the cursor, snapped.
fn move_grabbed(ui: &MainWindow, s: &mut State, start: Point, origin: Rect, p: Point, keys: Keys) {
    let (from, to) = (s.screen_to_world(start), s.screen_to_world(p));
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    let desired = Rect {
        min: Point::new(origin.min.x + dx, origin.min.y + dy),
        max: Point::new(origin.max.x + dx, origin.max.y + dy),
    };
    let ids = s.selection.ids().to_vec();
    // A single wall-mounted object hangs on a nearby wall instead.
    if let [id] = ids[..]
        && let Some(o) = s.document.scene().object(id).cloned()
    {
        let center = Point::new(
            (desired.min.x + desired.max.x) / 2.0,
            (desired.min.y + desired.max.y) / 2.0,
        );
        let size = o.transform.size(s.assets.base_size(&o.asset));
        if let Some((position, rotation)) = s.hang(ui, &o.asset, center, size, keys) {
            s.show_guides(ui, &[]);
            let t = Transform {
                position,
                rotation,
                ..o.transform
            };
            if let Err(e) =
                selection::set_transforms(s.document.editor_mut(), "move objects", vec![(id, t)])
            {
                s.status = format!("Could not move: {e}");
            }
            return;
        }
    }
    let snapped = s.snap_box(ui, &ids, desired, keys);
    let Some(current) = s.selection_bounds() else {
        return;
    };
    let delta = Point::new(
        desired.min.x + snapped.x - current.min.x,
        desired.min.y + snapped.y - current.min.y,
    );
    if delta.x.abs() > 1e-12 || delta.y.abs() > 1e-12 {
        let State {
            document,
            selection,
            ..
        } = s;
        if let Err(e) = selection::move_selection(document.editor_mut(), selection, delta) {
            s.status = format!("Could not move: {e}");
        }
    }
}

fn release(ui: &MainWindow, s: &mut State, p: Point, keys: Keys) {
    s.show_guides(ui, &[]);
    match std::mem::replace(&mut s.gesture, Gesture::None) {
        Gesture::Place { dragged: false, .. } => {
            let Some(asset) = s.selected_asset.clone() else {
                s.status = "Pick an asset in the Assets panel first".into();
                return;
            };
            let world = s.screen_to_world(p);
            let transform = s.drop_position(ui, &asset, world, &[], keys);
            s.show_guides(ui, &[]);
            let appearance = s.new_appearance(&asset);
            let State {
                services, document, ..
            } = s;
            let position = transform.position;
            s.status = match document.place_object_with(
                services.ids.as_mut(),
                asset,
                transform,
                appearance,
            ) {
                Ok(_) => format!("Placed at x {:.1}, y {:.1}", position.x, position.y),
                Err(e) => format!("Could not place object: {e}"),
            };
        }
        Gesture::Grab { moving: true, .. } => {
            s.document.editor_mut().commit_transaction();
            s.status = format!("Moved – {}", s.selection_status());
        }
        Gesture::Grab {
            id,
            was_selected: true,
            moving: false,
            ..
        } => {
            // A plain click on an already selected object selects just it.
            s.selection.set([id]);
            s.status = s.selection_status();
        }
        Gesture::Scale { .. } | Gesture::Rotate { .. } => {
            s.document.editor_mut().commit_transaction();
        }
        Gesture::FillRect {
            start,
            active: true,
        } => {
            ui.set_box_visible(false);
            fill::create_rect(ui, s, start, p, keys.ctrl);
        }
        Gesture::FillRect { active: false, .. } => fill::click(ui, s, p, keys.ctrl),
        Gesture::WallClick { dragged: false, .. } => wall::click(ui, s, p, keys.ctrl),
        Gesture::DoorClick { dragged: false, .. } => door::click(ui, s, p, keys.ctrl),
        Gesture::LightClick { dragged: false, .. } => light::click(ui, s, p, keys.ctrl),
        Gesture::NoteClick { dragged: false, .. } => note::click(ui, s, p, keys.ctrl),
        Gesture::Paint { .. } => terrain::end_stroke(s),
        Gesture::Scatter { .. } => s.document.editor_mut().commit_transaction(),
        Gesture::Liquid(_) => liquid::end(s),
        Gesture::PathClick { dragged: false, .. } => path::click(ui, s, p, keys.ctrl),
        Gesture::StampClick { dragged: false, .. } => {
            let world = s.screen_to_world(p);
            stamp::place(ui, s, world, keys.ctrl);
        }
        Gesture::PortalDrag {
            start,
            active: true,
        } => {
            ui.set_box_visible(false);
            portal::dragged(ui, s, start, p, keys.ctrl);
        }
        Gesture::PathPoint { .. } => {
            s.document.editor_mut().commit_transaction();
            s.status = "Path point moved".into();
        }
        Gesture::NoteDrag { moving: true, .. } => {
            s.document.editor_mut().commit_transaction();
            s.status = "Note moved".into();
        }
        Gesture::LightDrag { moving: true, .. } => {
            s.document.editor_mut().commit_transaction();
            s.status = "Light moved".into();
        }
        Gesture::WallVertex { .. } => {
            s.document.editor_mut().commit_transaction();
            s.status = "Wall point moved".into();
        }
        Gesture::DoorEnd { door, .. } => {
            s.document.editor_mut().commit_transaction();
            s.status = door::width_status(s, door);
        }
        Gesture::Box {
            start,
            additive,
            active: true,
        } => {
            ui.set_box_visible(false);
            s.selection.set_fill(None);
            s.selection.set_wall(None);
            s.selection.set_door(None);
            s.selection.set_light(None);
            s.selection.set_note(None);
            s.selection.set_path(None);
            s.selection.set_portal(None);
            let rect = Rect::spanning(s.screen_to_world(start), s.screen_to_world(p));
            let hits = selection::objects_in(s.document.scene(), rect);
            if additive {
                s.selection.extend(hits);
            } else {
                s.selection.set(hits);
            }
            s.status = s.selection_status();
        }
        Gesture::Box {
            additive: false,
            active: false,
            ..
        } => {
            // A click on empty space selects the floor fill there, if any.
            s.selection.clear();
            s.selection.set_wall(None);
            s.selection.set_door(None);
            s.selection.set_light(None);
            s.selection.set_note(None);
            s.selection.set_path(None);
            s.selection.set_portal(None);
            let world = s.screen_to_world(p);
            s.selection
                .set_path(paths::path_at(s.document.scene(), world, 0.0));
            s.selection.set_fill(
                s.selection
                    .path()
                    .is_none()
                    .then(|| fills::fill_at(s.document.scene(), world))
                    .flatten(),
            );
            s.status = if s.selection.path().is_some() {
                "Path selected – drag its points, Delete removes it".into()
            } else if s.selection.fill().is_some() {
                "Fill selected – Delete removes it".into()
            } else {
                s.selection_status()
            };
        }
        _ => {}
    }
}

/// An asset dragged from the browser is at window position `(x, y)`:
/// shows (and snaps) a preview object while over the map.
fn drag_asset(ui: &MainWindow, s: &mut State, hash: &str, x: f64, y: f64, keys: Keys) {
    let Some(asset) = ContentHash::parse(hash) else {
        return;
    };
    if !matches!(s.gesture, Gesture::DropAsset { .. }) {
        s.selected_asset = Some(asset.clone());
        s.gesture = Gesture::DropAsset {
            asset: asset.clone(),
            placed: None,
            cancelled: false,
        };
    }
    let Gesture::DropAsset {
        placed, cancelled, ..
    } = std::mem::replace(&mut s.gesture, Gesture::None)
    else {
        return;
    };
    let mut placed = placed;
    let p = Point::new(x - ui.get_map_x() as f64, y - ui.get_map_y() as f64);
    let over_map = !cancelled
        && (0.0..ui.get_map_width() as f64).contains(&p.x)
        && (0.0..ui.get_map_height() as f64).contains(&p.y);
    match (over_map, placed) {
        (true, None) => {
            let world = s.screen_to_world(p);
            let transform = s.drop_position(ui, &asset, world, &[], keys);
            let appearance = s.new_appearance(&asset);
            let State {
                services, document, ..
            } = s;
            document.editor_mut().begin_transaction("place object");
            match document.place_object_with(
                services.ids.as_mut(),
                asset.clone(),
                transform,
                appearance,
            ) {
                Ok(id) => placed = Some(id),
                Err(e) => s.status = format!("Could not place object: {e}"),
            }
        }
        (true, Some(id)) => {
            let world = s.screen_to_world(p);
            let target = s.drop_position(ui, &asset, world, &[id], keys);
            if let Some(mut t) = s.document.scene().object(id).map(|o| o.transform) {
                t.position = target.position;
                t.rotation = target.rotation;
                let result = selection::set_transforms(
                    s.document.editor_mut(),
                    "place object",
                    vec![(id, t)],
                );
                if let Err(e) = result {
                    s.status = format!("Could not move the preview: {e}");
                }
            }
        }
        (false, Some(_)) => {
            s.show_guides(ui, &[]);
            if let Err(e) = s.document.editor_mut().rollback_transaction() {
                s.status = format!("Could not remove the preview: {e}");
            }
            placed = None;
        }
        (false, None) => {}
    }
    s.gesture = Gesture::DropAsset {
        asset,
        placed,
        cancelled,
    };
}

/// The dragged asset was released: keeps the preview as a placed object.
fn drop_asset(ui: &MainWindow, s: &mut State) {
    s.show_guides(ui, &[]);
    if let Gesture::DropAsset {
        placed: Some(id), ..
    } = std::mem::replace(&mut s.gesture, Gesture::None)
    {
        s.document.editor_mut().commit_transaction();
        s.selection.set([id]);
        s.status = "Placed – 1 object selected".into();
    }
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    let on_press = with_state(
        ui,
        state,
        |ui, s, (button, x, y, shift, ctrl): (PointerEventButton, f32, f32, bool, bool)| {
            press(
                ui,
                s,
                button,
                Point::new(x as f64, y as f64),
                Keys { shift, ctrl },
            );
        },
    );
    ui.on_map_press(move |button, x, y, shift, ctrl| on_press((button, x, y, shift, ctrl)));

    let on_move = with_state(
        ui,
        state,
        |ui, s, (x, y, shift, ctrl): (f32, f32, bool, bool)| {
            let p = Point::new(x as f64, y as f64);
            drag(ui, s, p, Keys { shift, ctrl });
            s.hover = Some((p, ctrl));
            let world = s.screen_to_world(p);
            // The vision preview looks from the cursor, but not while
            // brushing: the brush isn't a token.
            if !matches!(ui.get_tool(), Tool::Terrain | Tool::Scatter | Tool::Liquid) {
                s.vision_from = Some(world);
            }
            ui.set_cursor_position(format!("x {:.1}  y {:.1}", world.x, world.y).into());
        },
    );
    ui.on_map_move(move |x, y, shift, ctrl| on_move((x, y, shift, ctrl)));

    let on_release = with_state(
        ui,
        state,
        |ui, s, (x, y, shift, ctrl): (f32, f32, bool, bool)| {
            release(ui, s, Point::new(x as f64, y as f64), Keys { shift, ctrl });
        },
    );
    ui.on_map_release(move |_button, x, y, shift, ctrl| on_release((x, y, shift, ctrl)));

    let on_zoom = with_state(ui, state, |_, s, (x, y, delta): (f32, f32, f32)| {
        let size = s.map_size;
        s.camera().zoom_at(
            Point::new(x as f64, y as f64),
            size,
            (delta as f64 * 0.0015).exp(),
        );
    });
    ui.on_map_zoom(move |x, y, delta| on_zoom((x, y, delta)));

    let on_drag_asset = with_state(
        ui,
        state,
        |ui, s, (hash, x, y, ctrl): (SharedString, f32, f32, bool)| {
            let keys = Keys { shift: false, ctrl };
            drag_asset(ui, s, &hash, x as f64, y as f64, keys);
        },
    );
    ui.on_drag_asset(move |hash, x, y, ctrl| on_drag_asset((hash, x, y, ctrl)));

    let on_drop_asset = with_state(ui, state, |ui, s, ()| drop_asset(ui, s));
    ui.on_drop_asset(move || on_drop_asset(()));
}
