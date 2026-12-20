//! The command palette (Ctrl+K, UI6, ADR-0059): the session's command
//! registry searched by name (ADR-0098); this shows the rows, sends what
//! is typed and the row picked.

use std::cell::Cell;

use mapsloth_session::{Intent, ViewSwitches};
use slint::{ModelRc, SharedString, VecModel};

use crate::{MainWindow, Shared, State, action, generated::CommandRow, intents::send, with_state};

/// The palette's revision shown.
#[derive(Default)]
pub struct Palette {
    shown: Cell<Option<u64>>,
}

/// The window's view switches, for the commands that flip them.
fn switches(ui: &MainWindow) -> ViewSwitches {
    ViewSwitches {
        light_preview: ui.get_light_preview(),
        levels_below: ui.get_levels_below(),
        vision_preview: ui.get_vision_preview(),
        editor_marks: ui.get_editor_marks(),
        legend: ui.get_show_legend(),
        wall_check: ui.get_wall_check(),
        snap_objects: ui.get_snap_objects(),
    }
}

/// Shows the palette's rows, when they changed.
pub fn show(ui: &MainWindow, s: &State) {
    let revision = s.session.palette_revision();
    if s.palette.shown.replace(Some(revision)) == Some(revision) {
        return;
    }
    let rows: Vec<CommandRow> = s
        .session
        .palette_rows()
        .into_iter()
        .map(|r| CommandRow {
            head: r.head,
            group: SharedString::from(r.group),
            label: r.label.into(),
            detail: r.detail.into(),
        })
        .collect();
    ui.set_command_rows(ModelRc::new(VecModel::from(rows)));
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    ui.on_command_search(with_state(ui, state, |ui, s, text: SharedString| {
        send(ui, s, Intent::PaletteSearch(text.into()));
        ui.set_command_index(0);
    }));
    ui.on_command_run(with_state(ui, state, |ui, s, index: i32| {
        if let Ok(index) = usize::try_from(index) {
            send(ui, s, Intent::RunPaletteRow(index));
        }
    }));
    ui.on_command_opened(action(ui, state, |ui, s| {
        send(ui, s, Intent::PaletteOpened(switches(ui)));
        ui.set_command_index(0);
    }));
}
