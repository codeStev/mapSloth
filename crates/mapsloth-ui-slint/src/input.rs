//! Mouse input on the map: pan, place, select, move and box-select.

use mapsloth_application::{ports::AssetLookup, selection};
use mapsloth_domain::{
    color::Appearance,
    geometry::{Point, Rect},
    id::ObjectId,
};
use slint::platform::PointerEventButton;

use crate::{MainWindow, Shared, State, Tool, with_state};

/// A press that moves more than this many logical pixels is a drag.
const CLICK_SLOP: f64 = 4.0;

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
        origin: Point,
        was_selected: bool,
        moving: bool,
    },
    /// Left press on empty space in the Select tool; a selection box once dragged.
    Box {
        start: Point,
        additive: bool,
        active: bool,
    },
}

fn beyond_slop(a: Point, b: Point) -> bool {
    (a.x - b.x).hypot(a.y - b.y) > CLICK_SLOP
}

fn press(ui: &MainWindow, s: &mut State, button: PointerEventButton, p: Point, shift: bool) {
    let tool = ui.get_tool();
    s.gesture = match (button, tool) {
        (PointerEventButton::Left, Tool::Place) => Gesture::Place {
            start: p,
            dragged: false,
        },
        (PointerEventButton::Left, Tool::Select) => {
            let world = s.screen_to_world(p);
            match selection::hit_test(s.document.scene(), s.assets.as_ref(), world) {
                Some(id) if shift => {
                    s.selection.toggle(id);
                    s.status = s.selection_status();
                    Gesture::None
                }
                Some(id) => {
                    let was_selected = s.selection.contains(id);
                    if !was_selected {
                        s.selection.set([id]);
                        s.status = s.selection_status();
                    }
                    let origin = s
                        .document
                        .scene()
                        .object(id)
                        .map(|o| o.transform.position)
                        .unwrap_or(world);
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
                    additive: shift,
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

fn drag(ui: &MainWindow, s: &mut State, p: Point, snap: bool) {
    match &mut s.gesture {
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
            id,
            origin,
            moving,
            ..
        } => {
            if !*moving && beyond_slop(*start, p) {
                *moving = true;
                s.document.editor_mut().begin_transaction("move objects");
            }
            if *moving {
                let (start, id, origin) = (*start, *id, *origin);
                let (from, to) = (s.screen_to_world(start), s.screen_to_world(p));
                let mut target = Point::new(origin.x + to.x - from.x, origin.y + to.y - from.y);
                if snap {
                    target = Point::new(
                        (target.x * 2.0).round() / 2.0,
                        (target.y * 2.0).round() / 2.0,
                    );
                }
                let current = s
                    .document
                    .scene()
                    .object(id)
                    .map_or(target, |o| o.transform.position);
                let delta = Point::new(target.x - current.x, target.y - current.y);
                if delta != Point::default() {
                    let State {
                        document,
                        selection,
                        ..
                    } = s;
                    if let Err(e) =
                        selection::move_selection(document.editor_mut(), selection, delta)
                    {
                        s.status = format!("Could not move: {e}");
                    }
                }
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
        Gesture::None => {}
    }
}

fn release(ui: &MainWindow, s: &mut State, p: Point) {
    match std::mem::replace(&mut s.gesture, Gesture::None) {
        Gesture::Place { dragged: false, .. } => {
            let Some(asset) = s.selected_asset.clone() else {
                s.status = "Pick an asset in the Assets panel first".into();
                return;
            };
            let world = s.screen_to_world(p);
            let appearance = Appearance {
                mask_color: s.color.filter(|_| s.assets.colorable(&asset)),
                ..Appearance::default()
            };
            let State {
                services, document, ..
            } = s;
            s.status = match document.place_object(services.ids.as_mut(), asset, world, appearance)
            {
                Ok(_) => format!("Placed at x {:.1}, y {:.1}", world.x, world.y),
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
        Gesture::Box {
            start,
            additive,
            active: true,
        } => {
            ui.set_box_visible(false);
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
            s.selection.clear();
            s.status = s.selection_status();
        }
        _ => {}
    }
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    let on_press = with_state(
        ui,
        state,
        |ui, s, (button, x, y, shift): (PointerEventButton, f32, f32, bool)| {
            press(ui, s, button, Point::new(x as f64, y as f64), shift);
        },
    );
    ui.on_map_press(move |button, x, y, shift, _ctrl| on_press((button, x, y, shift)));

    let on_move = with_state(ui, state, |ui, s, (x, y, ctrl): (f32, f32, bool)| {
        let p = Point::new(x as f64, y as f64);
        drag(ui, s, p, ctrl);
        let world = s.screen_to_world(p);
        ui.set_cursor_position(format!("x {:.1}  y {:.1}", world.x, world.y).into());
    });
    ui.on_map_move(move |x, y, _shift, ctrl| on_move((x, y, ctrl)));

    let on_release = with_state(ui, state, |ui, s, (x, y): (f32, f32)| {
        release(ui, s, Point::new(x as f64, y as f64));
    });
    ui.on_map_release(move |_button, x, y, _shift, _ctrl| on_release((x, y)));

    let on_zoom = with_state(ui, state, |_, s, (x, y, delta): (f32, f32, f32)| {
        let size = s.map_size;
        s.camera().zoom_at(
            Point::new(x as f64, y as f64),
            size,
            (delta as f64 * 0.0015).exp(),
        );
    });
    ui.on_map_zoom(move |x, y, delta| on_zoom((x, y, delta)));
}
