//! Sending the map straight into a running VTT (ADR-0073) and *VTT
//! connections* (ADR-0077): the session decides and runs the requests
//! (ADR-0098); this shows its lists and notes, fills the fields when it
//! says so, and sends what the user picked and typed.

use std::cell::Cell;

use mapsloth_session::{ConnForm, Intent, SendForm};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{
    MainWindow, Shared, State, action, export,
    generated::{ConnectionState, ExportState, VttRow},
    intents::send,
    with_state,
};

/// What the VTT dialogs last showed.
#[derive(Default)]
pub struct Vtt {
    /// The session's VTT revision shown.
    shown: Cell<Option<u64>>,
}

/// An index from the window, if it is one.
fn index(i: i32) -> Option<usize> {
    usize::try_from(i).ok()
}

fn int(i: usize) -> i32 {
    i32::try_from(i).unwrap_or(i32::MAX)
}

/// Shows the send dialog's and *VTT connections*' lists and notes as the
/// session has them, when they changed.
pub fn show(ui: &MainWindow, s: &State) {
    let revision = s.session.vtt_revision();
    if s.vtt.shown.replace(Some(revision)) == Some(revision) {
        return;
    }
    let view = s.session.vtt_view();
    let strings = |v: Vec<String>| {
        ModelRc::new(VecModel::from(
            v.into_iter().map(SharedString::from).collect::<Vec<_>>(),
        ))
    };
    ui.global::<ExportState>()
        .set_targets(strings(view.targets));
    ui.global::<ExportState>().set_vtt_busy(view.busy);
    ui.global::<ExportState>().set_vtt_note(view.note.into());
    ui.global::<ExportState>()
        .set_vtt_worlds(strings(view.worlds));
    ui.global::<ExportState>()
        .set_vtt_world(view.world.map_or(-1, int));
    let rows: Vec<VttRow> = view
        .rows
        .into_iter()
        .map(|r| VttRow {
            label: r.label.into(),
            depth: r.depth,
            folder: r.folder,
            meta: r.meta.into(),
        })
        .collect();
    ui.global::<ExportState>()
        .set_vtt_rows(ModelRc::new(VecModel::from(rows)));
    ui.global::<ExportState>().set_vtt_row(int(view.row));
    ui.global::<ExportState>().set_vtt_plan(view.plan.into());
    ui.global::<ExportState>()
        .set_vtt_blocked(view.blocked.into());
    let conn = s.session.conn_view();
    ui.global::<ConnectionState>()
        .set_names(strings(conn.names));
    ui.global::<ConnectionState>()
        .set_index(conn.index.map_or(-1, int));
    ui.global::<ConnectionState>().set_kind(conn.kind.into());
    ui.global::<ConnectionState>()
        .set_has_key(!conn.kept.is_empty());
    ui.global::<ConnectionState>().set_kept(conn.kept.into());
    ui.global::<ConnectionState>().set_note(conn.note.into());
    ui.global::<ConnectionState>().set_busy(conn.busy);
}

/// What the send dialog's fields hold.
fn send_form(ui: &MainWindow) -> SendForm {
    let export_state = ui.global::<ExportState>();
    SendForm {
        scene_name: export_state.get_vtt_scene_name().into(),
        navigation: export_state.get_vtt_navigation(),
        activate: export_state.get_vtt_activate(),
        start_view: export_state.get_vtt_start_view(),
        ppc: export::resolution(ui),
    }
}

/// What *VTT connections*' fields hold.
fn conn_form(ui: &MainWindow) -> ConnForm {
    let connection_state = ui.global::<ConnectionState>();
    ConnForm {
        name: connection_state.get_name().into(),
        url: connection_state.get_url().into(),
        key: connection_state.get_key().into(),
        smaller: connection_state.get_smaller(),
    }
}

/// The session's events for the VTT dialogs (fields to fill, dialogs to
/// open or close); `false` if `event` isn't one.
pub fn handle(ui: &MainWindow, event: &mapsloth_session::Event) -> bool {
    let connection_state = ui.global::<ConnectionState>();
    let export_state = ui.global::<ExportState>();
    use mapsloth_session::Event;
    match event {
        Event::FillSendFields {
            scene_name,
            navigation,
            activate,
            start_view,
        } => {
            export_state.set_vtt_scene_name(scene_name.as_str().into());
            export_state.set_vtt_navigation(*navigation);
            export_state.set_vtt_activate(*activate);
            export_state.set_vtt_start_view(*start_view);
        }
        Event::FillConnFields { name, url, smaller } => {
            connection_state.set_name(name.as_str().into());
            connection_state.set_url(url.as_str().into());
            connection_state.set_smaller(*smaller);
            connection_state.set_key(SharedString::new());
        }
        Event::ConnKeyTaken => connection_state.set_key(SharedString::new()),
        Event::FolderCreated => {
            export_state.set_vtt_new_folder(SharedString::new());
            export_state.set_vtt_adding_folder(false);
        }
        Event::CloseSendDialog => ui.invoke_close_export(),
        Event::SendTargetReset => export_state.set_target(0),
        // Later: their handlers borrow the state the sender holds.
        Event::OpenVttConnections => {
            let _ = ui
                .as_weak()
                .upgrade_in_event_loop(|ui| ui.invoke_ui_command("vtt-connections".into()));
        }
        Event::OpenSendDialog(target) => {
            let target = int(*target);
            let _ = ui
                .as_weak()
                .upgrade_in_event_loop(move |ui| ui.invoke_open_send(target));
        }
        Event::WindowCommand(name) => {
            let name = SharedString::from(name.as_str());
            let _ = ui
                .as_weak()
                .upgrade_in_event_loop(move |ui| ui.invoke_ui_command(name));
        }
        _ => return false,
    }
    true
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    let connection_state = ui.global::<ConnectionState>();
    let export_state = ui.global::<ExportState>();
    export_state.on_vtt_refresh(action(ui, state, |ui, s| {
        send(ui, s, Intent::VttRefresh);
    }));
    export_state.on_vtt_send(action(ui, state, |ui, s| {
        send(ui, s, Intent::VttSend(send_form(ui)));
    }));
    export_state.on_vtt_world_picked(action(ui, state, |ui, s| {
        send(
            ui,
            s,
            Intent::VttWorldPicked(index(ui.global::<ExportState>().get_vtt_world())),
        );
    }));
    export_state.on_vtt_row_picked(action(ui, state, |ui, s| {
        if let Some(row) = index(ui.global::<ExportState>().get_vtt_row()) {
            let scene_name = ui.global::<ExportState>().get_vtt_scene_name().into();
            send(ui, s, Intent::VttRowPicked { row, scene_name });
        }
    }));
    export_state.on_vtt_quick_send(action(ui, state, |ui, s| {
        let ppc = export::resolution(ui);
        send(ui, s, Intent::VttQuickSend { ppc });
    }));
    export_state.on_vtt_create_folder(action(ui, state, |ui, s| {
        send(
            ui,
            s,
            Intent::VttCreateFolder(ui.global::<ExportState>().get_vtt_new_folder().into()),
        );
    }));
    export_state.on_vtt_opened(action(ui, state, |ui, s| {
        let target = index(ui.global::<ExportState>().get_target()).unwrap_or(0);
        send(ui, s, Intent::VttOpened(target));
    }));
    export_state.on_vtt_target_changed(action(ui, state, |ui, s| {
        let target = index(ui.global::<ExportState>().get_target()).unwrap_or(0);
        send(ui, s, Intent::VttTargetChanged(target));
    }));
    // The door sound download reports its steps here.
    export_state.on_vtt_progress(with_state(ui, state, |_, s, step: SharedString| {
        s.status = step.into();
    }));
    connection_state.on_opened(action(ui, state, |ui, s| {
        send(ui, s, Intent::ConnOpened);
    }));
    connection_state.on_picked(action(ui, state, |ui, s| {
        if let Some(index) = index(ui.global::<ConnectionState>().get_index()) {
            let form = conn_form(ui);
            send(ui, s, Intent::ConnPicked { index, form });
        }
    }));
    connection_state.on_add(action(ui, state, |ui, s| {
        send(ui, s, Intent::ConnAdd(conn_form(ui)));
    }));
    connection_state.on_remove(action(ui, state, |ui, s| {
        send(ui, s, Intent::ConnRemove);
    }));
    connection_state.on_forget_key(action(ui, state, |ui, s| {
        send(ui, s, Intent::ConnForgetKey);
    }));
    connection_state.on_check(action(ui, state, |ui, s| {
        send(ui, s, Intent::ConnCheck(conn_form(ui)));
    }));
    connection_state.on_apply(action(ui, state, |ui, s| {
        send(ui, s, Intent::ConnApply(conn_form(ui)));
    }));
}
