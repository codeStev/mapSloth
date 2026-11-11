//! The Light tool and light editing: place lights, select and drag them,
//! resize ([ and ]), switch them on and off (O), recolor them (palette).

use std::fmt::Write;

use mapsloth_application::{
    lights,
    snap::{self, SnapMode},
};
use mapsloth_domain::{color::Color, geometry::Point, id::LightId, scene::DistanceUnit};
use slint::SharedString;

use crate::{MainWindow, Shared, State, action, with_state};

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
            s.selection.set_light(Some(id));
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
    if let Some(id) = s.selection.light()
        && s.document.scene().light(id).is_none()
    {
        s.selection.set_light(None);
    }
}

/// Removes the selected light. Returns `false` if none is selected.
pub fn delete_selected(s: &mut State) -> bool {
    let Some(id) = s.selection.take_light() else {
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
    let Some(id) = s.selection.light() else {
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
    let (Some(id), Some(color)) = (s.selection.light(), color) else {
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
        .selection
        .light()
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

/// Formats a radius in the grid's unit, without needless decimals.
fn length(cells: f64, cell_size: f64) -> String {
    let v = (cells * cell_size * 100.0).round() / 100.0;
    format!("{v}")
}

/// Shows the selected light's radii in the tool panel when the light or
/// its radii changed, leaving what is being typed alone otherwise.
pub fn show(ui: &MainWindow, s: &State) {
    let scene = s.document.scene();
    let light = s.selection.light().and_then(|id| scene.light(id));
    ui.set_light_selected(light.is_some());
    let unit = match &scene.grid.unit {
        DistanceUnit::Feet => "ft".to_string(),
        DistanceUnit::Meters => "m".to_string(),
        DistanceUnit::Other(u) => u.clone(),
    };
    ui.set_light_unit(unit.into());
    let key = light.map(|l| (l.id, l.bright, l.dim, scene.grid.cell_size));
    if s.shown_light.get() == key {
        return;
    }
    s.shown_light.set(key);
    if let Some(l) = light {
        ui.set_light_bright(length(l.bright, scene.grid.cell_size).into());
        ui.set_light_dim(length(l.dim, scene.grid.cell_size).into());
    }
}

fn parse(text: &str) -> Option<f64> {
    text.trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.0)
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    let radii = with_state(
        ui,
        state,
        |_, s, (bright, dim): (SharedString, SharedString)| {
            let Some(id) = s.selection.light() else {
                return;
            };
            let cell = s.document.scene().grid.cell_size.max(f64::EPSILON);
            let (Some(bright), Some(dim)) = (parse(&bright), parse(&dim)) else {
                s.status = "Enter the radii as numbers".into();
                s.shown_light.set(None);
                return;
            };
            let (bright, dim) = (bright / cell, dim / cell);
            s.status = match lights::edit_light(s.document.editor_mut(), id, |l| {
                l.bright = bright.min(dim);
                l.dim = dim;
            }) {
                Ok(()) => "Light radii changed".into(),
                Err(e) => format!("Could not change the light: {e}"),
            };
            // Show the clamped values.
            s.shown_light.set(None);
        },
    );
    ui.on_light_radii_accepted(move |bright, dim| radii((bright, dim)));
    // The slider scales from the radii at the start of the drag; the whole
    // drag is one undo step.
    ui.on_lights_scaling(with_state(ui, state, |_, s, factor: f32| {
        if s.light_scale_base.is_none() {
            s.document.editor_mut().begin_transaction("scale lights");
            s.light_scale_base = Some(s.document.scene().level_lights().cloned().collect());
        }
        let base = s.light_scale_base.clone().unwrap_or_default();
        s.status =
            match lights::scale_lights_from(s.document.editor_mut(), &base, f64::from(factor)) {
                Ok(0) => "There are no lights on this level".into(),
                Ok(n) => format!("Scaling {n} lights ×{factor:.2}"),
                Err(e) => format!("Could not scale the lights: {e}"),
            };
        s.shown_light.set(None);
    }));
    ui.on_lights_scaling_done(action(ui, state, |_, s| {
        if s.light_scale_base.take().is_some() {
            s.document.editor_mut().commit_transaction();
        }
    }));
    ui.on_resize_light(with_state(ui, state, |_, s, factor: f32| {
        let Some(id) = s.selection.light() else {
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
