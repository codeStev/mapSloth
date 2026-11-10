//! The Light tool and light editing: place lights, select and drag them,
//! resize ([ and ]), switch them on and off (O), recolor them (palette).

use std::fmt::Write;

use mapsloth_application::{
    lights,
    snap::{self, SnapMode},
};
use mapsloth_domain::{color::Color, geometry::Point, id::LightId};

use crate::{MainWindow, Shared, State, with_state};

/// How close (logical pixels) a click must be to a light to select it.
pub const LIGHT_REACH: f64 = 10.0;

impl State {
    /// `screen` in world units, snapped to half cells unless snapping is off.
    pub fn light_point(&mut self, ui: &MainWindow, screen: Point, ctrl: bool) -> Point {
        let world = self.screen_to_world(screen);
        let off = ctrl || ui.get_snap_mode() == 0;
        if off {
            world
        } else {
            snap::snap_point_on(self.document.scene().grid.kind, world, SnapMode::HalfCells)
        }
    }
}

/// A click in the Light tool: a light there.
pub fn click(ui: &MainWindow, s: &mut State, screen: Point, ctrl: bool) {
    let at = s.light_point(ui, screen, ctrl);
    let State {
        services, document, ..
    } = s;
    s.status = match lights::place_light(document.editor_mut(), services.ids.as_mut(), at, None) {
        Ok(id) => {
            s.selected_light = Some(id);
            "Light added – [ and ] resize it, O switches it, the palette recolors it".into()
        }
        Err(e) => format!("Could not add the light: {e}"),
    };
}

/// Moves light `id` to `to` (within the drag's transaction).
pub fn drag_to(s: &mut State, id: LightId, to: Point) {
    if s.document
        .scene()
        .light(id)
        .is_some_and(|l| l.position == to)
    {
        return;
    }
    if let Err(e) = lights::edit_light(s.document.editor_mut(), id, |l| l.position = to) {
        s.status = format!("Could not move the light: {e}");
    }
}

/// Forgets a selected light that no longer exists (e.g. after undo).
pub fn retain_selected(s: &mut State) {
    if let Some(id) = s.selected_light
        && s.document.scene().light(id).is_none()
    {
        s.selected_light = None;
    }
}

/// Removes the selected light. Returns `false` if none is selected.
pub fn delete_selected(s: &mut State) -> bool {
    let Some(id) = s.selected_light.take() else {
        return false;
    };
    s.status = match lights::remove_light(s.document.editor_mut(), id) {
        Ok(()) => "Light deleted".into(),
        Err(e) => format!("Could not delete the light: {e}"),
    };
    true
}

/// Switches the selected light on or off. Returns `false` if none is selected.
pub fn toggle_selected(s: &mut State) -> bool {
    let Some(id) = s.selected_light else {
        return false;
    };
    s.status = match lights::edit_light(s.document.editor_mut(), id, |l| l.on = !l.on) {
        Ok(()) => "Light switched".into(),
        Err(e) => format!("Could not switch the light: {e}"),
    };
    true
}

/// Recolors the selected light. Returns `false` if none is selected.
pub fn recolor_selected(s: &mut State, color: Option<Color>) -> bool {
    let (Some(id), Some(color)) = (s.selected_light, color) else {
        return false;
    };
    s.status = match lights::edit_light(s.document.editor_mut(), id, |l| l.color = color) {
        Ok(()) => format!("Light color {}", color.to_hex()),
        Err(e) => format!("Could not recolor the light: {e}"),
    };
    true
}

/// Outline of the selected light's dim radius (two arcs), if any.
pub fn highlight(s: &State) -> Option<String> {
    let light = s
        .selected_light
        .and_then(|id| s.document.scene().light(id))?;
    let camera = s.camera?;
    let c = camera.world_to_screen(light.position, s.map_size);
    let r = light.dim * camera.zoom;
    let mut out = String::new();
    let _ = write!(
        out,
        "M {:.1} {:.1} A {r:.1} {r:.1} 0 1 0 {:.1} {:.1} A {r:.1} {r:.1} 0 1 0 {:.1} {:.1}",
        c.x - r,
        c.y,
        c.x + r,
        c.y,
        c.x - r,
        c.y
    );
    Some(out)
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    ui.on_resize_light(with_state(ui, state, |_, s, factor: f32| {
        let Some(id) = s.selected_light else {
            return;
        };
        s.status = match lights::scale_light(s.document.editor_mut(), id, factor as f64) {
            Ok(()) => s
                .document
                .scene()
                .light(id)
                .map(|l| format!("Light radius {:.1} / {:.1} cells", l.bright, l.dim))
                .unwrap_or_default(),
            Err(e) => format!("Could not resize the light: {e}"),
        };
    }));
}
