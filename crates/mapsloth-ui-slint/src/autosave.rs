//! Autosave (ADR-0029): a timer keeps recovery copies of unsaved maps;
//! at startup, copies left by a crash are offered for restoring.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use mapsloth_application::autosave;
use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use slint::{Timer, TimerMode};

use crate::{MainWindow, Shared, State, with_state};

/// How often unsaved changes are autosaved.
const INTERVAL: Duration = Duration::from_secs(30);

/// Starts the autosave timer; keep the returned timer alive.
pub fn start(ui: &MainWindow, state: &Shared) -> Timer {
    let tick = with_state(ui, state, |_, s, ()| {
        let State {
            autosave,
            document,
            services,
            ..
        } = s;
        if let Err(e) = autosave.tick(document, services.recovery.as_ref()) {
            s.status = format!("Autosave failed: {e}");
        }
    });
    let timer = Timer::default();
    timer.start(TimerMode::Repeated, INTERVAL, move || tick(()));
    timer
}

/// Drops the current map's recovery copy (its changes were saved or
/// deliberately discarded).
pub fn discard(s: &mut State) {
    let State {
        autosave,
        document,
        services,
        ..
    } = s;
    let _ = autosave.discard(document, services.recovery.as_ref());
}

fn ago(saved_at: u64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    match now.saturating_sub(saved_at) / 60 {
        0 => "less than a minute ago".into(),
        1 => "a minute ago".into(),
        m if m < 120 => format!("{m} minutes ago"),
        m => format!("{} hours ago", m / 60),
    }
}

/// Offers recovery copies left by an earlier run, newest first. The first
/// one restored becomes the open map; declined copies are deleted.
pub fn offer_restore(s: &mut State) {
    let Ok(pending) = autosave::pending(s.services.recovery.as_ref()) else {
        return;
    };
    for recovery in pending {
        let place = recovery
            .original
            .as_ref()
            .map(|p| format!(" ({})", p.display()))
            .unwrap_or_default();
        let answer = MessageDialog::new()
            .set_level(MessageLevel::Warning)
            .set_title("Restore unsaved changes?")
            .set_description(format!(
                "MapSloth closed without saving “{}”{place}. The last autosave is from {}.\n\nRestore it? “No” deletes the autosave.",
                recovery.name,
                ago(recovery.saved_at)
            ))
            .set_buttons(MessageButtons::YesNo)
            .show();
        if answer != MessageDialogResult::Yes {
            let _ = s.services.recovery.remove(&recovery.key);
            continue;
        }
        match autosave::restore(s.services.recovery.as_ref(), &recovery) {
            Ok(document) => {
                s.set_document(document);
                s.status = format!("Restored “{}” – save to keep it", recovery.name);
                return;
            }
            Err(e) => s.status = format!("Could not restore “{}”: {e}", recovery.name),
        }
    }
}
