//! What runs in the background (ADR-0137) in the window: the status bar's
//! line and its list.

use std::{cell::Cell, path::Path};

use mapsloth_session::{Activity, ActivityState as Stand, Intent};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::{
    MainWindow, Shared, State, action,
    generated::{ActivityRow, ActivityState},
    intents::send,
    location::reveal,
    with_state,
};

/// Which state of the activities the window shows.
#[derive(Default)]
pub struct Activities {
    shown: Cell<u64>,
}

fn stand(state: Stand) -> i32 {
    match state {
        Stand::Running => 0,
        Stand::Stopping => 1,
        Stand::Done => 2,
        Stand::Failed => 3,
        Stand::Stopped => 4,
    }
}

fn row(a: Activity) -> ActivityRow {
    ActivityRow {
        id: i32::try_from(a.id).unwrap_or_default(),
        title: a.title.into(),
        text: a.text.into(),
        state: stand(a.state),
        share: a.share.unwrap_or(-1.0),
        can_stop: a.can_stop,
        can_retry: a.can_retry,
        file: a
            .files
            .first()
            .map(|f| f.display().to_string())
            .unwrap_or_default()
            .into(),
    }
}

/// Lists the activities again after a change.
pub fn show(ui: &MainWindow, s: &State) {
    let revision = s.session.activities_revision();
    if s.activities.shown.replace(revision) == revision {
        return;
    }
    let state = ui.global::<ActivityState>();
    let summary = s.session.activity_summary();
    state.set_state(summary.as_ref().map_or(2, |a| stand(a.state)));
    state.set_share(summary.as_ref().and_then(|a| a.share).unwrap_or(-1.0));
    state.set_fresh(summary.as_ref().is_some_and(|a| a.fresh));
    state.set_summary(summary.map(|a| a.text).unwrap_or_default().into());
    let rows: Vec<ActivityRow> = s.session.activities().into_iter().map(row).collect();
    // The rows stay while they tell their progress: a button being pressed
    // must not go away.
    let shown = state.get_rows();
    let same = shown.iter().map(|r| r.id).eq(rows.iter().map(|r| r.id));
    if same {
        for (i, row) in rows.into_iter().enumerate() {
            shown.set_row_data(i, row);
        }
    } else {
        state.set_rows(ModelRc::new(VecModel::from(rows)));
    }
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    let a = ui.global::<ActivityState>();
    a.on_seen(action(ui, state, |ui, s| {
        send(ui, s, Intent::ActivitiesSeen);
    }));
    a.on_clear(action(ui, state, |ui, s| {
        send(ui, s, Intent::ClearActivities);
    }));
    a.on_stop(with_state(ui, state, |ui, s, id: i32| {
        send(ui, s, Intent::StopActivity(id.unsigned_abs().into()));
    }));
    a.on_retry(with_state(ui, state, |ui, s, id: i32| {
        send(ui, s, Intent::RetryActivity(id.unsigned_abs().into()));
    }));
    a.on_show_file(with_state(ui, state, |_, s, file: SharedString| {
        if let Err(e) = reveal(Path::new(file.as_str())) {
            s.status = format!("Could not open the file manager: {e}");
        }
    }));
}
