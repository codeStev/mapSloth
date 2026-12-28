//! The command palette (Ctrl+K, UI6, ADR-0059): the session's command
//! registry searched by name (ADR-0098); this shows the rows, sends what
//! is typed and the row picked.

use std::cell::Cell;

use mapsloth_session::{Intent, ViewSwitches};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{
    MainWindow, Shared, State, action,
    generated::{CommandRow, CommandState, ViewState},
    intents::send,
    theme, with_state,
};

/// The palette's revision shown.
#[derive(Default)]
pub struct Palette {
    shown: Cell<Option<u64>>,
}

/// The window's view switches, for the commands that flip them.
fn switches(ui: &MainWindow) -> ViewSwitches {
    let view_state = ui.global::<ViewState>();
    ViewSwitches {
        light_preview: view_state.get_light_preview(),
        levels_below: view_state.get_levels_below(),
        vision_preview: view_state.get_vision_preview(),
        editor_marks: view_state.get_editor_marks(),
        legend: view_state.get_show_legend(),
        wall_check: view_state.get_wall_check(),
        snap_objects: view_state.get_snap_objects(),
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
    ui.global::<CommandState>()
        .set_rows(ModelRc::new(VecModel::from(rows)));
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    let command_state = ui.global::<CommandState>();
    command_state.on_search(with_state(ui, state, |ui, s, text: SharedString| {
        send(ui, s, Intent::PaletteSearch(text.into()));
        ui.global::<CommandState>().set_index(0);
    }));
    command_state.on_run(with_state(ui, state, |ui, s, index: i32| {
        if let Ok(index) = usize::try_from(index) {
            send(ui, s, Intent::RunPaletteRow(index));
        }
    }));
    command_state.on_opened(action(ui, state, |ui, s| {
        let opened = Intent::PaletteOpened {
            switches: switches(ui),
            choices: theme::choices(&s.themes),
        };
        send(ui, s, opened);
        ui.global::<CommandState>().set_index(0);
    }));
}
