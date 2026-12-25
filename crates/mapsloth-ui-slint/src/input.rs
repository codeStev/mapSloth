//! Mouse input on the map: panning with the right or middle button, the
//! left button for the active tool (`hosted.rs`), and drag-and-drop from
//! the asset browser.

use mapsloth_session::Intent;
use mapsloth_session::app::Guide;
use mapsloth_session::domain::{geometry::Point, scene::ContentHash};
use mapsloth_session::plugin_api::PointerPhase;
use slint::{ComponentHandle, SharedString, platform::PointerEventButton};

use crate::{
    MainWindow, Shared, State,
    generated::{LibraryState, MapState, StatusState, ViewState},
    hosted,
    intents::send,
    with_state,
};

/// A press that moves more than this many logical pixels is a drag.
const CLICK_SLOP: f64 = 4.0;

/// What the mouse is doing between press and release.
pub enum Gesture {
    None,
    /// Right or middle button.
    Pan {
        start: Point,
        last: Point,
        active: bool,
    },
    /// Left button down in the active tool (`hosted.rs`).
    Hosted,
}

fn beyond_slop(a: Point, b: Point) -> bool {
    a.distance(b) > CLICK_SLOP
}

/// Modifier keys of a pointer event.
#[derive(Clone, Copy)]
struct Keys {
    shift: bool,
    /// Held Ctrl turns snapping off.
    ctrl: bool,
}

/// Shows the lines the dragged object snapped to.
pub fn show_guides(ui: &MainWindow, s: &State) {
    let map_state = ui.global::<MapState>();
    map_state.set_guide_v_visible(false);
    map_state.set_guide_h_visible(false);
    let Some(camera) = s.session.camera() else {
        return;
    };
    for guide in s.session.guides() {
        match *guide {
            Guide::Vertical(x) => {
                map_state
                    .set_guide_v(camera.world_to_screen(Point::new(x, 0.0), s.map_size).x as f32);
                map_state.set_guide_v_visible(true);
            }
            Guide::Horizontal(y) => {
                map_state
                    .set_guide_h(camera.world_to_screen(Point::new(0.0, y), s.map_size).y as f32);
                map_state.set_guide_h_visible(true);
            }
        }
    }
}

/// The mouse button that opens the tool wheel (ADR-0105), by the setting's
/// index in the View menu.
fn wheel_button(index: i32) -> PointerEventButton {
    match index {
        1 => PointerEventButton::Forward,
        2 => PointerEventButton::Other,
        _ => PointerEventButton::Back,
    }
}

fn press(ui: &MainWindow, s: &mut State, button: PointerEventButton, p: Point, keys: Keys) {
    if button == wheel_button(ui.global::<ViewState>().get_wheel_button()) {
        // Not in the middle of a stroke or of panning.
        if matches!(s.gesture, Gesture::None) {
            send(ui, s, Intent::ToggleToolWheel(p));
        }
        return;
    }
    s.gesture = match button {
        PointerEventButton::Left => {
            hosted::pointer(ui, s, PointerPhase::Press, p, keys.shift, keys.ctrl);
            Gesture::Hosted
        }
        PointerEventButton::Right | PointerEventButton::Middle => {
            hosted::settle(ui, s);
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
    match &mut s.gesture {
        Gesture::Pan {
            start,
            last,
            active,
        } => {
            *active |= beyond_slop(*start, p);
            if *active {
                let by = Point::new(p.x - last.x, p.y - last.y);
                *last = p;
                send(ui, s, Intent::Pan(by));
            }
        }
        Gesture::Hosted => hosted::pointer(ui, s, PointerPhase::Drag, p, keys.shift, keys.ctrl),
        Gesture::None => {}
    }
}

fn release(ui: &MainWindow, s: &mut State, p: Point, keys: Keys) {
    if let Gesture::Hosted = std::mem::replace(&mut s.gesture, Gesture::None) {
        hosted::pointer(ui, s, PointerPhase::Release, p, keys.shift, keys.ctrl);
    }
}

/// An asset dragged from the browser is at window position `(x, y)`:
/// the session shows (and snaps) a preview object while over the map.
fn drag_asset(ui: &MainWindow, s: &mut State, hash: &str, x: f64, y: f64, ctrl: bool) {
    let Some(asset) = ContentHash::parse(hash) else {
        return;
    };
    hosted::drag_over(ui, s, &asset, Point::new(x, y));
    let p = Point::new(x - ui.get_map_x() as f64, y - ui.get_map_y() as f64);
    let over_map = (0.0..ui.get_map_width() as f64).contains(&p.x)
        && (0.0..ui.get_map_height() as f64).contains(&p.y);
    let at = over_map.then_some(p);
    send(ui, s, Intent::DragAsset { asset, at, ctrl });
}

/// The dragged asset was let go: a tool panel under it takes it, else the
/// preview stays as a placed object.
fn drop_asset(ui: &MainWindow, s: &mut State) {
    hosted::dropped(ui, s);
    send(ui, s, Intent::DropAsset);
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    let map_state = ui.global::<MapState>();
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
    map_state.on_press(move |button, x, y, shift, ctrl| on_press((button, x, y, shift, ctrl)));

    let on_move = with_state(
        ui,
        state,
        |ui, s, (x, y, shift, ctrl): (f32, f32, bool, bool)| {
            let p = Point::new(x as f64, y as f64);
            if matches!(s.gesture, Gesture::None) {
                hosted::pointer(ui, s, PointerPhase::Hover, p, shift, ctrl);
            }
            drag(ui, s, p, Keys { shift, ctrl });
            s.hover = Some((p, ctrl));
            let world = s.screen_to_world(p);
            // The vision preview looks from the cursor, but not while
            // brushing: the brush isn't a token.
            if !hosted::is_brush(s) {
                s.vision_from = Some(world);
            }
            ui.global::<StatusState>()
                .set_cursor_position(format!("x {:.1}  y {:.1}", world.x, world.y).into());
        },
    );
    map_state.on_move(move |x, y, shift, ctrl| on_move((x, y, shift, ctrl)));

    let on_release = with_state(
        ui,
        state,
        |ui, s, (x, y, shift, ctrl): (f32, f32, bool, bool)| {
            release(ui, s, Point::new(x as f64, y as f64), Keys { shift, ctrl });
        },
    );
    map_state.on_release(move |button, x, y, shift, ctrl| {
        // The wheel's button starts no gesture, so it ends none either.
        let extra = [
            PointerEventButton::Back,
            PointerEventButton::Forward,
            PointerEventButton::Other,
        ];
        if !extra.contains(&button) {
            on_release((x, y, shift, ctrl));
        }
    });

    let on_zoom = with_state(ui, state, |ui, s, (x, y, delta): (f32, f32, f32)| {
        let at = Point::new(f64::from(x), f64::from(y));
        let factor = (f64::from(delta) * 0.0015).exp();
        send(ui, s, Intent::Zoom { at, factor });
    });
    map_state.on_zoom(move |x, y, delta| on_zoom((x, y, delta)));

    let on_drag_asset = with_state(
        ui,
        state,
        |ui, s, (hash, x, y, ctrl): (SharedString, f32, f32, bool)| {
            drag_asset(ui, s, &hash, f64::from(x), f64::from(y), ctrl);
        },
    );
    ui.global::<LibraryState>()
        .on_drag_asset(move |hash, x, y, ctrl| on_drag_asset((hash, x, y, ctrl)));

    let on_drop_asset = with_state(ui, state, |ui, s, ()| drop_asset(ui, s));
    ui.global::<LibraryState>()
        .on_drop_asset(move || on_drop_asset(()));
}
