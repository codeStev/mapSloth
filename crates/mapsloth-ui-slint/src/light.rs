//! The Light tool and light editing: place lights, select and drag them,
//! resize ([ and ]), switch them on and off (O), recolor them (palette).

use std::fmt::Write;

use mapsloth_application::lights;
use mapsloth_domain::color::Color;

use crate::{MainWindow, Shared, State, with_state};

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

pub fn connect(ui: &MainWindow, state: &Shared) {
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
