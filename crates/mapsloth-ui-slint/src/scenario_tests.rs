//! The desktop's scenario runner (ADR-0108): the scenarios in
//! `scenarios/` on the real window (Slint's testing backend, ADR-0087),
//! each press done as the desktop does it, questions answered through
//! `files::scripted` instead of native dialogs.

use std::path::Path;

use i_slint_backend_testing::ElementHandle;
use mapsloth_session::scenario::{self, Scenario, Step};

use crate::{
    App,
    files::scripted::{SCRIPTED, Scripted},
    window_tests::{on_ui_thread, settle, window},
};

/// Clicks the button labelled `label` (dialogs included).
fn click(app: &App, label: &str) {
    ElementHandle::find_by_accessible_label(&app.ui, label)
        .next()
        .unwrap_or_else(|| panic!("no `{label}` button"))
        .invoke_accessible_default_action();
}

/// Presses the element `id` as a user of the desktop does.
fn press(app: &App, id: &str) {
    match id {
        "new-map" => {
            // File → New map… opens the size popup; Create makes the map.
            app.ui.invoke_ui_command("new-map".into());
            settle();
            click(app, "Create");
        }
        "save" => app.ui.invoke_ui_command("save".into()),
        other => panic!("the desktop driver can't press `{other}`"),
    }
    settle();
}

/// What the text element `id` shows.
fn text(app: &App, id: &str) -> String {
    match id {
        "title" => app.ui.get_document_title().into(),
        "status" => app.ui.get_status().into(),
        other => panic!("the desktop driver can't read `{other}`"),
    }
}

fn run(s: Scenario) {
    on_ui_thread(move || {
        let app = window();
        SCRIPTED.with(|scripted| {
            *scripted.borrow_mut() = Some(Scripted {
                replies: Default::default(),
                folder: "/scenario".into(),
                unanswered: Vec::new(),
            });
        });
        for step in &s.steps {
            match step {
                Step::Answer(reply) => SCRIPTED.with(|scripted| {
                    if let Some(scripted) = scripted.borrow_mut().as_mut() {
                        scripted.replies.push_back(*reply);
                    }
                }),
                Step::Press(id) => press(&app, id),
                Step::Expect {
                    id,
                    how,
                    text: expected,
                } => {
                    let shown = text(&app, id);
                    assert!(
                        how.fits(&shown, expected),
                        "{}: {id} shows {shown:?}, expected {how:?} {expected:?}",
                        s.name
                    );
                }
            }
        }
        let left = SCRIPTED.with(|scripted| scripted.borrow_mut().take());
        let left = left.expect("the scenario's answers");
        assert!(
            left.unanswered.is_empty(),
            "{}: nobody answers {:?}",
            s.name,
            left.unanswered
        );
        assert!(
            left.replies.is_empty(),
            "{}: answers nobody asked for: {:?}",
            s.name,
            left.replies
        );
    });
}

#[test]
fn every_scenario_runs_on_the_desktop() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
    for s in scenario::all(&dir).unwrap() {
        run(s);
    }
}
