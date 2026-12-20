//! The session's scenario runner (ADR-0108): the scenarios in
//! `scenarios/`, each press sent as the intent the UIs send.

use std::{collections::VecDeque, path::Path};

use mapsloth_domain::geometry::Point;

use crate::{
    Event, Intent,
    scenario::{self, Reply, Scenario, Step},
    tests::Fixture,
};

/// The intent pressing `id` sends.
fn intent(id: &str) -> Intent {
    match id {
        "new-map" => Intent::NewMap(Point::new(30.0, 20.0)),
        "save" => Intent::SaveMap,
        other => panic!("no intent for `{other}`"),
    }
}

/// Whether an event asks something (the UIs answer those).
fn asks(event: &Event) -> bool {
    matches!(
        event,
        Event::AskPath(..)
            | Event::AskSaveChanges { .. }
            | Event::AskRestore { .. }
            | Event::AskShrinkMap { .. }
            | Event::AskPacks { .. }
            | Event::AskImportRestricted { .. }
            | Event::AskUpdateScene { .. }
            | Event::AskReplaceScene { .. }
            | Event::AskReplaceFiles { .. }
            | Event::AskRemoveTerrain { .. }
    )
}

fn run(s: &Scenario) {
    let folder = Path::new("/scenario");
    let mut f = Fixture::new();
    let mut replies: VecDeque<Reply> = VecDeque::new();
    let mut status = String::new();
    for step in &s.steps {
        match step {
            Step::Answer(reply) => replies.push_back(*reply),
            Step::Press(id) => {
                let mut events: VecDeque<Event> = f.send(intent(id)).into();
                while let Some(event) = events.pop_front() {
                    if !asks(&event) {
                        continue;
                    }
                    let reply = replies
                        .pop_front()
                        .unwrap_or_else(|| panic!("{}: nobody answers {event:?}", s.name));
                    let answer = scenario::answer(reply, &event, folder).unwrap_or_else(|| {
                        panic!("{}: {reply:?} doesn't answer {event:?}", s.name)
                    });
                    events.extend(f.send(Intent::Answer(answer)));
                }
                if let Some(said) = f.session.take_status() {
                    status = said;
                }
            }
            Step::Expect { id, how, text } => {
                let shown = match *id {
                    "title" => f.session.document().title(),
                    "status" => status.clone(),
                    other => panic!("no text `{other}`"),
                };
                assert!(
                    how.fits(&shown, text),
                    "{}: {id} shows {shown:?}, expected {how:?} {text:?}",
                    s.name
                );
            }
        }
    }
    assert!(
        replies.is_empty(),
        "{}: answers nobody asked for: {replies:?}",
        s.name
    );
}

#[test]
fn every_scenario_runs_on_the_session() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
    let all = scenario::all(&dir).unwrap();
    for s in &all {
        run(s);
    }
}
