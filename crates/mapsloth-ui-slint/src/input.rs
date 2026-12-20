//! Mouse input on the map: panning with the right or middle button, the
//! left button for the active tool (`hosted.rs`), and drag-and-drop from
//! the asset browser.

use mapsloth_application::{
    ports::AssetLookup,
    selection,
    snap::{self, Guide, SnapMode, SnapSettings},
};
use mapsloth_domain::{
    color::Appearance,
    geometry::{Point, Transform},
    id::ObjectId,
    scene::ContentHash,
};
use mapsloth_plugin_api::PointerPhase;
use slint::{SharedString, platform::PointerEventButton};

use mapsloth_session::Intent;

use crate::{MainWindow, Shared, State, hosted, intents::send, with_state};

/// A press that moves more than this many logical pixels is a drag.
const CLICK_SLOP: f64 = 4.0;
/// How far (logical pixels) beyond its back edge a wall-mounted object
/// looks for a wall to hang on.
const WALL_MOUNT_REACH: f64 = 24.0;
/// How close (logical pixels) other objects' edges attract.
const SNAP_REACH: f64 = 10.0;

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
    /// Dragging an asset from the browser; `placed` is the preview object
    /// while the cursor is over the map (inside an open transaction).
    DropAsset {
        asset: ContentHash,
        placed: Option<ObjectId>,
        cancelled: bool,
    },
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

impl State {
    pub fn world_to_screen(&mut self, p: Point) -> Point {
        let size = self.map_size;
        self.camera().world_to_screen(p, size)
    }

    /// Snap settings from the status bar; held Ctrl toggles snapping, like in
    /// the tools ([`ToolView::snap`]).
    fn snap_settings(&mut self, ui: &MainWindow, keys: Keys) -> SnapSettings {
        let mode = usize::try_from(ui.get_snap_mode())
            .ok()
            .and_then(|i| SnapMode::ALL.get(i).copied())
            .unwrap_or_default();
        let toolbar = SnapSettings {
            mode,
            objects: ui.get_snap_objects(),
            threshold: SNAP_REACH / self.camera().zoom,
        };
        if !keys.ctrl {
            return toolbar;
        }
        if toolbar.mode == SnapMode::Off && !toolbar.objects {
            SnapSettings {
                mode: SnapMode::Cells,
                objects: true,
                ..toolbar
            }
        } else {
            SnapSettings {
                mode: SnapMode::Off,
                objects: false,
                threshold: 0.0,
            }
        }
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

    /// Where a new `asset` goes when dropped at `world`; shows the guides.
    fn drop_position(
        &mut self,
        ui: &MainWindow,
        asset: &ContentHash,
        world: Point,
        exclude: &[ObjectId],
        keys: Keys,
    ) -> Transform {
        let settings = self.snap_settings(ui, keys);
        let reach = WALL_MOUNT_REACH / self.camera().zoom;
        let (transform, guides) = snap::placement(
            self.session.document().scene(),
            self.assets.as_ref(),
            asset,
            world,
            exclude,
            settings,
            reach,
        );
        self.show_guides(ui, &guides);
        transform
    }

    /// Appearance of a new object of `asset`: the current color if it's colorable.
    /// The palette color applied to a new object of `asset`: its red mask
    /// for colorable assets, a tint for grey textures meant to be tinted.
    pub fn new_appearance(&self, asset: &ContentHash) -> Appearance {
        Appearance {
            mask_color: self
                .session
                .color()
                .filter(|_| self.assets.colorable(asset)),
            tint: self.session.color().filter(|_| self.assets.tintable(asset)),
        }
    }
}

fn press(ui: &MainWindow, s: &mut State, button: PointerEventButton, p: Point, keys: Keys) {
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
        Gesture::DropAsset { .. } | Gesture::None => {}
    }
}

fn release(ui: &MainWindow, s: &mut State, p: Point, keys: Keys) {
    if let Gesture::Hosted = std::mem::replace(&mut s.gesture, Gesture::None) {
        hosted::pointer(ui, s, PointerPhase::Release, p, keys.shift, keys.ctrl);
    }
}

/// An asset dragged from the browser is at window position `(x, y)`:
/// shows (and snaps) a preview object while over the map.
fn drag_asset(ui: &MainWindow, s: &mut State, hash: &str, x: f64, y: f64, keys: Keys) {
    let Some(asset) = ContentHash::parse(hash) else {
        return;
    };
    hosted::drag_over(ui, s, &asset, Point::new(x, y));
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
                services, session, ..
            } = s;
            session
                .document_mut()
                .editor_mut()
                .begin_transaction("place object");
            match session.document_mut().place_object_with(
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
            if let Some(mut t) = s.session.document().scene().object(id).map(|o| o.transform) {
                t.position = target.position;
                t.rotation = target.rotation;
                let result = selection::set_transforms(
                    s.session.document_mut().editor_mut(),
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
            if let Err(e) = s.session.document_mut().editor_mut().rollback_transaction() {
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
    if hosted::dropped(ui, s) {
        s.gesture = Gesture::None;
        return;
    }
    if let Gesture::DropAsset {
        placed: Some(_), ..
    } = std::mem::replace(&mut s.gesture, Gesture::None)
    {
        s.session.document_mut().editor_mut().commit_transaction();
        // Not selected (like the Place tool): a colour picked next is for
        // the next object, not this one.
        s.status = "Placed – Ctrl+Z takes it back".into();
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

    let on_zoom = with_state(ui, state, |ui, s, (x, y, delta): (f32, f32, f32)| {
        let at = Point::new(f64::from(x), f64::from(y));
        let factor = (f64::from(delta) * 0.0015).exp();
        send(ui, s, Intent::Zoom { at, factor });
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
