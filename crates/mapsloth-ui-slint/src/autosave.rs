//! Autosave (ADR-0029): a timer tells the session to keep recovery copies
//! of unsaved maps, and changed settings are stored; at startup, copies left by a crash are offered.

use std::time::Duration;

use mapsloth_session::Intent;
use slint::{Timer, TimerMode};

use crate::{MainWindow, Shared, State, intents, settings, with_state};

/// Starts the autosave timer; keep the returned timer alive.
pub fn start(ui: &MainWindow, state: &Shared) -> Timer {
    let tick = with_state(ui, state, |ui, s, ()| {
        intents::send(ui, s, Intent::AutosaveTick);
        settings::save_changes(ui, s);
    });
    let interval = Duration::from_secs(state.borrow().autosave_seconds.into());
    let timer = Timer::default();
    timer.start(TimerMode::Repeated, interval, move || tick(()));
    timer
}

/// Offers recovery copies left by an earlier run, newest first. The first
/// one restored becomes the open map; declined copies are deleted.
pub fn offer_restore(ui: &MainWindow, s: &mut State) {
    intents::send(ui, s, Intent::OfferRecoveries);
}
