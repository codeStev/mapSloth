//! Exporting the map: the session asks for the file, bakes and writes on
//! a background job (ADR-0098); this shows the export dialog's summary and
//! sends the intent.

use mapsloth_plugin_api::Exporter;
use mapsloth_session::Intent;
pub use mapsloth_session::RESOLUTIONS;
use slint::{ModelRc, SharedString, VecModel};

use crate::{MainWindow, Shared, State, action, intents::send, vtt, with_state};

/// The export summary for `exporter` at `ppc` pixels per cell, and how
/// many things the checklist says need a look.
pub(crate) fn summary(s: &State, exporter: &dyn Exporter, ppc: u32) -> (Vec<String>, usize) {
    let library = s.assets.library.borrow();
    s.session.summary_for(exporter, ppc, library.as_ref())
}

/// The export dialog's state: formats, the summary for the chosen one.
fn show_summary(ui: &MainWindow, s: &State) {
    let names: Vec<SharedString> = s
        .session
        .export_formats()
        .into_iter()
        .map(Into::into)
        .collect();
    let count = names.len();
    ui.set_export_formats(ModelRc::new(VecModel::from(names)));
    let index = usize::try_from(ui.get_export_format())
        .ok()
        .filter(|i| *i < count)
        .unwrap_or(0);
    ui.set_export_targets(ModelRc::new(VecModel::from(vtt::targets(s))));
    let ppc = resolution(ui);
    let (lines, issues) = match vtt::chosen(ui, s) {
        Some(conn) => summary(s, conn.link.exporter(), ppc),
        None => {
            let library = s.assets.library.borrow();
            let Some(found) = s.session.export_summary(index, ppc, library.as_ref()) else {
                return;
            };
            found
        }
    };
    let lines: Vec<SharedString> = lines.into_iter().map(Into::into).collect();
    ui.set_export_summary(ModelRc::new(VecModel::from(lines)));
    ui.set_export_issues(i32::try_from(issues).unwrap_or(i32::MAX));
}

/// The export resolution set in the dialog or the Map menu.
pub(crate) fn resolution(ui: &MainWindow) -> u32 {
    usize::try_from(ui.get_export_resolution())
        .ok()
        .and_then(|i| RESOLUTIONS.get(i).copied())
        .unwrap_or(100)
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    ui.on_export_map(action(ui, state, |ui, s| {
        let format = usize::try_from(ui.get_export_format()).unwrap_or(0);
        let ppc = resolution(ui);
        send(ui, s, Intent::Export { format, ppc });
    }));
    ui.on_export_opened(action(ui, state, |ui, s| show_summary(ui, s)));
    // Sending to a VTT reports here until it moves into the session.
    ui.on_export_finished(with_state(ui, state, |_, s, message: SharedString| {
        s.exporting = false;
        s.status = message.into();
    }));
}
