//! Mods (ADR-0134) in the window: the session keeps and runs them; this
//! shows the mod manager and the Mods menu and sends intents.

use std::{cell::Cell, path::Path};

use mapsloth_session::{CommandGroup, Intent, ViewSwitches};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{
    MainWindow, Shared, State, action,
    generated::{ModCommand, ModRow, ModState},
    hosted,
    intents::send,
    location::open_folder,
    with_state,
};

/// Which state of the mods the window shows.
#[derive(Default)]
pub struct Mods {
    shown: Cell<u64>,
}

/// Lists the mods, their commands and all tools again after a change.
pub fn show(ui: &MainWindow, s: &State) {
    let revision = s.session.mods_revision();
    if s.mods.shown.replace(revision) == revision {
        return;
    }
    let rows: Vec<ModRow> = s
        .session
        .mods()
        .into_iter()
        .map(|m| ModRow {
            id: m.id.into(),
            name: m.name.into(),
            by: m.by.into(),
            description: m.description.into(),
            may: m.may.into(),
            on: m.on,
            problem: m.problem.into(),
            log: m.log.into(),
        })
        .collect();
    let commands: Vec<ModCommand> = s
        .session
        .commands(&ViewSwitches::default())
        .into_iter()
        .filter(|c| c.group == CommandGroup::Mods)
        .map(|c| ModCommand {
            id: c.id.into(),
            label: c.label.into(),
        })
        .collect();
    let state = ui.global::<ModState>();
    state.set_rows(ModelRc::new(VecModel::from(rows)));
    state.set_commands(ModelRc::new(VecModel::from(commands)));
    hosted::list_tools(ui, s);
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    let m = ui.global::<ModState>();
    m.set_folder(state.borrow().session.mods_folder().into());
    m.on_show_folder(action(ui, state, |_, s| {
        if let Err(e) = open_folder(Path::new(&s.session.mods_folder())) {
            s.status = format!("Could not open the mods folder: {e}");
        }
    }));
    m.on_install(action(ui, state, |ui, s| {
        send(ui, s, Intent::InstallMod);
    }));
    let switch = with_state(ui, state, |ui, s, (id, on): (SharedString, bool)| {
        let id = id.into();
        send(ui, s, Intent::SwitchMod { id, on });
    });
    m.on_switch(move |id, on| switch((id, on)));
    m.on_remove(with_state(ui, state, |ui, s, id: SharedString| {
        send(ui, s, Intent::RemoveMod(id.into()));
    }));
    m.on_run(with_state(ui, state, |ui, s, id: SharedString| {
        send(ui, s, Intent::RunCommand(id.into()));
    }));
}
