//! The Light tool and light editing: place lights, select and drag them,
//! resize ([ and ]), switch them on and off (O), recolor them (palette).

use std::fmt::Write;

use mapsloth_session::Intent;

use crate::{MainWindow, Shared, State, intents::send, with_state};

/// Outline of the selected light's dim radius (two arcs), or of its beam
/// (a wedge from the light), if any.
pub fn highlight(s: &State) -> Option<String> {
    let light = s
        .session
        .selection()
        .light()
        .and_then(|id| s.session.document().scene().light(id))?;
    let camera = s.session.camera()?;
    let c = camera.world_to_screen(light.position, s.map_size);
    let r = light.dim * camera.zoom;
    let mut out = String::new();
    if light.directional() {
        let half = light.angle.to_radians() / 2.0;
        let at = |a: f64| (c.x + r * a.cos(), c.y + r * a.sin());
        let (a, b) = (at(light.heading() - half), at(light.heading() + half));
        let large = u8::from(light.angle > 180.0);
        let _ = write!(
            out,
            "M {:.1} {:.1} L {:.1} {:.1} A {r:.1} {r:.1} 0 {large} 1 {:.1} {:.1} Z",
            c.x, c.y, a.0, a.1, b.0, b.1
        );
        return Some(out);
    }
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
    ui.on_resize_light(with_state(ui, state, |ui, s, factor: f32| {
        send(ui, s, Intent::ResizeLight(f64::from(factor)));
    }));
}
