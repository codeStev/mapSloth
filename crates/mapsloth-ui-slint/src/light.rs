//! The Light tool and light editing: place lights, select and drag them,
//! resize ([ and ]), switch them on and off (O), recolor them (palette).

use mapsloth_session::Intent;
use slint::ComponentHandle;

use crate::{MainWindow, Shared, generated::EditState, intents::send, with_state};

pub fn connect(ui: &MainWindow, state: &Shared) {
    ui.global::<EditState>()
        .on_resize_light(with_state(ui, state, |ui, s, factor: f32| {
            send(ui, s, Intent::ResizeLight(f64::from(factor)));
        }));
}
