//! "Ready for the VTT?" (UI5, ADR-0059): the session checks the map
//! (ADR-0098); this asks it to check again a moment after the map changes
//! and when the list opens, and shows its rows.

use std::{cell::RefCell, time::Duration};

use mapsloth_session::{CheckRow, CheckState, Intent};
use slint::{ComponentHandle, ModelRc, Timer, TimerMode, VecModel};

use crate::{
    MainWindow, Shared, State, action, generated, generated::ChecklistState, intents::send,
    with_state,
};

/// How often the checklist looks whether the map changed.
const INTERVAL: Duration = Duration::from_millis(1500);

/// The rows last shown.
#[derive(Default)]
pub struct Checklist {
    shown: RefCell<Vec<CheckRow>>,
}

/// Shows the session's checklist, when it changed.
pub fn show(ui: &MainWindow, s: &State) {
    let rows = s.session.checklist();
    if *s.checklist.shown.borrow() == rows {
        return;
    }
    *s.checklist.shown.borrow_mut() = rows.to_vec();
    let shown: Vec<generated::CheckRow> = rows
        .iter()
        .map(|r| generated::CheckRow {
            state: match r.state {
                CheckState::Ok => 0,
                CheckState::Warn => 1,
                CheckState::Note => 2,
            },
            title: r.title.as_str().into(),
            detail: r.detail.as_str().into(),
            action: r.action.as_str().into(),
        })
        .collect();
    ui.global::<ChecklistState>()
        .set_rows(ModelRc::new(VecModel::from(shown)));
    ui.global::<ChecklistState>()
        .set_issues(i32::try_from(s.session.checklist_issues()).unwrap_or(i32::MAX));
}

/// Connects the checklist; keep the returned timer alive.
pub fn connect(ui: &MainWindow, state: &Shared) -> Timer {
    ui.global::<ChecklistState>()
        .on_opened(action(ui, state, |ui, s| {
            send(ui, s, Intent::Check { force: true });
        }));
    ui.global::<ChecklistState>()
        .on_action(with_state(ui, state, |ui, s, index: i32| {
            if let Ok(index) = usize::try_from(index) {
                send(ui, s, Intent::CheckAction(index));
            }
        }));
    let (weak, state) = (ui.as_weak(), state.clone());
    let timer = Timer::default();
    timer.start(TimerMode::Repeated, INTERVAL, move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        // Skipped while a callback holds the state; the next tick checks.
        if let Ok(mut s) = state.try_borrow_mut() {
            send(&ui, &mut s, Intent::Check { force: false });
            show(&ui, &s);
        }
    });
    timer
}
