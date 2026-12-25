//! Service plugins (ADR-0038) in the status bar: the session hosts them
//! (ADR-0098); this lists them and switches them on and off.

use std::collections::BTreeMap;

use mapsloth_session::Intent;
use mapsloth_session::plugin_api::ToolSettings;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{
    MainWindow, Shared, State,
    generated::{ServiceRow, StatusState},
    intents::send,
    with_state,
};

/// Lists the services and whether they run.
pub fn show(ui: &MainWindow, s: &State) {
    let rows: Vec<ServiceRow> = s
        .session
        .service_rows()
        .into_iter()
        .map(|r| ServiceRow {
            id: r.id.into(),
            name: r.name.into(),
            on: r.on,
        })
        .collect();
    ui.global::<StatusState>()
        .set_service_rows(ModelRc::new(VecModel::from(rows)));
}

/// Takes over the services' options and starts the enabled ones.
pub fn restore(ui: &MainWindow, s: &mut State, settings: &BTreeMap<String, ToolSettings>) {
    s.session.restore_services(settings);
    if let Some(status) = s.session.take_status() {
        s.status = status;
    }
    show(ui, s);
}

/// The services' options for the settings file.
pub fn settings(s: &State) -> BTreeMap<String, ToolSettings> {
    s.session.service_settings()
}

/// Stops every running service (the app is closing).
pub fn stop_all(s: &mut State) {
    s.session.stop_services();
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    ui.global::<StatusState>().on_service_toggled(with_state(
        ui,
        state,
        |ui, s, id: SharedString| {
            send(ui, s, Intent::ToggleService(id.into()));
            show(ui, s);
        },
    ));
    show(ui, &state.borrow());
}
