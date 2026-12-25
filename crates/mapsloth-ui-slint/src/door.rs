//! Doors in the Select tool: select them, resize them by their ends,
//! toggle them open (the Door tool is in `mapsloth-tools`).

use mapsloth_session::Intent;
use slint::ComponentHandle;

use crate::{MainWindow, Shared, action, generated::EditState, intents::send};

pub fn connect(ui: &MainWindow, state: &Shared) {
    ui.global::<EditState>()
        .on_toggle_selected(action(ui, state, |ui, s| {
            send(ui, s, Intent::ToggleSelected);
        }));
}
