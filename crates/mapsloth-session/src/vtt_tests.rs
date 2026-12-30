//! Scenarios of sending to a VTT and of *VTT connections*.

use std::collections::BTreeMap;

use mapsloth_application::secrets::SecretStore;
use mapsloth_plugin_api::SceneState;

use crate::{Answer, ConnForm, Event, Intent, SendForm, tests::Fixture};

/// Polls until `done` holds; panics after a few seconds.
fn poll_until(f: &mut Fixture, done: impl Fn(&Fixture) -> bool) -> Vec<Event> {
    let mut events = Vec::new();
    for _ in 0..1000 {
        events.extend(f.send(Intent::Poll));
        if done(f) {
            return events;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("never happened: {events:?}");
}

/// Polls until an event `wanted` comes; returns it.
fn poll_for(f: &mut Fixture, wanted: impl Fn(&Event) -> bool) -> Event {
    for _ in 0..1000 {
        if let Some(event) = f.send(Intent::Poll).into_iter().find(|e| wanted(e)) {
            return event;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("the event never came");
}

fn status(f: &mut Fixture) -> String {
    f.session.take_status().unwrap_or_default()
}

/// One connection, "foundry", with its relay and key.
fn connected(f: &mut Fixture) {
    let mut options = BTreeMap::new();
    options.insert(
        "foundry".to_string(),
        BTreeMap::from([("url".to_string(), "http://relay:3010".to_string())]),
    );
    f.session.restore_vtt_settings(options);
    f.secrets.set("foundry", "secret").unwrap();
}

fn form() -> SendForm {
    SendForm {
        scene_name: "Cave".into(),
        navigation: true,
        activate: false,
        start_view: false,
        ppc: 50,
    }
}

/// Opens the send dialog on the connection, with "Dev" listed and picked.
fn dialog_on_dev(f: &mut Fixture) {
    f.send(Intent::VttOpened(0));
    f.send(Intent::VttTargetChanged(1));
    assert!(f.session.vtt_view().busy, "listing the worlds");
    poll_until(f, |f| !f.session.vtt_view().busy);
    let view = f.session.vtt_view();
    assert_eq!(view.worlds, ["Dev (Foundry 14)"]);
    assert_eq!(view.note, "1 world, 1 open. Pick the one to send to.");
    f.send(Intent::VttWorldPicked(Some(0)));
    poll_until(f, |f| f.session.vtt_view().rows.len() == 2);
}

#[test]
fn settings_from_before_named_connections_become_the_first_one() {
    let mut f = Fixture::new();
    connected(&mut f);
    assert_eq!(f.session.vtt_targets(), ["File", "Foundry VTT"]);
    assert!(f.session.vtt_exporter(1).is_some());
    assert!(f.session.vtt_exporter(0).is_none(), "File");
    assert!(f.session.vtt_target().is_none(), "no world sent to yet");
}

#[test]
fn a_map_is_sent_into_the_picked_folder_and_remembered() {
    let mut f = Fixture::new();
    connected(&mut f);
    dialog_on_dev(&mut f);
    let view = f.session.vtt_view();
    assert_eq!(view.rows[1].label, "Maps");
    f.send(Intent::VttRowPicked {
        row: 1,
        scene_name: "Cave".into(),
    });
    assert!(
        f.session.vtt_view().plan.contains("Maps"),
        "{}",
        f.session.vtt_view().plan
    );
    let events = f.send(Intent::VttSend(form()));
    assert!(events.contains(&Event::CloseSendDialog));
    assert_eq!(
        f.session.document().scene().name,
        "Cave",
        "the map takes the name"
    );
    assert_eq!(f.activity().title, "Send to Foundry VTT: Cave");
    assert_eq!(f.activity().text, "Checking “Dev”…");
    poll_until(&mut f, |f| !f.session.exporting());
    assert_eq!(f.activity().text, "Sent to “Dev”: scene created, 1 image.");
    assert_eq!(f.link.sent.lock().unwrap().len(), 1);
    // Services send there now (ADR-0074).
    let target = f.session.vtt_target().expect("remembered");
    assert_eq!(target.world, "fvtt_1");
    assert!(target.scene.is_some());
    let saved = f.session.vtt_settings();
    assert_eq!(saved["foundry"]["folder"], "f1");
    assert_eq!(saved["foundry"]["last"], "1");
}

#[test]
fn updating_a_scene_sent_before_asks_first() {
    let mut f = Fixture::new();
    connected(&mut f);
    dialog_on_dev(&mut f);
    *f.link.state.lock().unwrap() = SceneState::Sent;
    f.send(Intent::VttSend(form()));
    let asked = poll_for(&mut f, |e| matches!(e, Event::AskUpdateScene { .. }));
    assert_eq!(
        asked,
        Event::AskUpdateScene {
            name: "Cave".into(),
            world: "Dev".into()
        }
    );
    f.send(Intent::Answer(Answer::SendScene(false)));
    assert_eq!(status(&mut f), "Not sent");
    assert!(f.session.activities().is_empty());
    assert!(!f.session.exporting());
    assert!(f.link.sent.lock().unwrap().is_empty());
}

#[test]
fn a_scene_mapsloth_didn_t_send_is_replaced_only_when_agreed() {
    let mut f = Fixture::new();
    connected(&mut f);
    dialog_on_dev(&mut f);
    *f.link.state.lock().unwrap() = SceneState::Other;
    f.send(Intent::VttSend(form()));
    let asked = poll_for(&mut f, |e| matches!(e, Event::AskReplaceScene { .. }));
    assert_eq!(
        asked,
        Event::AskReplaceScene {
            world: "Dev".into()
        }
    );
    f.send(Intent::Answer(Answer::SendScene(true)));
    poll_until(&mut f, |f| !f.session.exporting());
    assert_eq!(f.link.sent.lock().unwrap().len(), 1);
}

#[test]
fn update_in_foundry_sends_where_the_map_went_last_without_the_dialog() {
    let mut f = Fixture::new();
    let events = f.send(Intent::VttQuickSend { ppc: 50 });
    assert_eq!(events, vec![Event::OpenVttConnections], "nothing set up");
    connected(&mut f);
    let events = f.send(Intent::VttQuickSend { ppc: 50 });
    assert_eq!(
        events,
        vec![Event::OpenSendDialog(1)],
        "no world picked yet"
    );
    dialog_on_dev(&mut f);
    f.send(Intent::VttSend(form()));
    poll_until(&mut f, |f| !f.session.exporting());
    *f.link.state.lock().unwrap() = SceneState::Sent;
    let events = f.send(Intent::VttQuickSend { ppc: 50 });
    assert!(
        events.is_empty(),
        "no question for its own scene: {events:?}"
    );
    assert_eq!(f.activity().text, "Looking for the scene in Foundry VTT…");
    poll_until(&mut f, |f| !f.session.exporting());
    assert_eq!(f.activity().text, "Sent to “Dev”: scene updated, 1 image.");
    let sent = f.link.sent.lock().unwrap().clone();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0], sent[1], "the same scene again");
}

#[test]
fn a_new_folder_is_created_inside_the_picked_one_and_picked() {
    let mut f = Fixture::new();
    connected(&mut f);
    dialog_on_dev(&mut f);
    f.send(Intent::VttRowPicked {
        row: 1,
        scene_name: String::new(),
    });
    f.send(Intent::VttCreateFolder("  Dungeons ".into()));
    assert_eq!(f.session.vtt_view().note, "Creating “Dungeons”…");
    let events = poll_until(&mut f, |f| f.session.vtt_view().rows.len() == 3);
    assert!(events.contains(&Event::FolderCreated));
    let view = f.session.vtt_view();
    assert_eq!(view.note, "Folder “Maps / Dungeons” created.");
    assert_eq!(view.rows[view.row].label, "Dungeons", "picked next");
}

#[test]
fn sending_without_a_key_or_a_world_says_what_is_missing() {
    let mut f = Fixture::new();
    connected(&mut f);
    f.secrets.delete("foundry").unwrap();
    f.send(Intent::VttTargetChanged(1));
    assert_eq!(
        f.session.vtt_view().note,
        "this connection has no API key: set it in VTT connections"
    );
    f.secrets.set("foundry", "secret").unwrap();
    f.send(Intent::VttRefresh);
    poll_until(&mut f, |f| !f.session.vtt_view().busy);
    f.send(Intent::VttWorldPicked(None));
    f.send(Intent::VttSend(form()));
    assert_eq!(
        f.session.vtt_view().note,
        "Pick a world first (↻ lists them)."
    );
    assert!(!f.session.exporting());
}

#[test]
fn the_send_dialog_says_why_it_cant_send() {
    let mut f = Fixture::new();
    connected(&mut f);
    let blocked = |f: &Fixture| f.session.vtt_view().blocked;
    f.send(Intent::VttOpened(0));
    assert_eq!(blocked(&f), "No world to send to yet.");
    f.send(Intent::VttTargetChanged(1));
    assert_eq!(blocked(&f), "Waiting for the relay…");
    poll_until(&mut f, |f| !f.session.vtt_view().busy);
    assert_eq!(blocked(&f), "Pick a world to send to.");
    f.send(Intent::VttWorldPicked(Some(0)));
    poll_until(&mut f, |f| f.session.vtt_view().rows.len() == 2);
    assert_eq!(blocked(&f), "");
    let idle = f.session.vtt_revision();
    f.send(Intent::VttSend(form()));
    assert_eq!(blocked(&f), "An export is still running.");
    assert_ne!(f.session.vtt_revision(), idle, "the dialogs look again");
    poll_until(&mut f, |f| !f.session.exporting());
    assert_eq!(blocked(&f), "");

    *f.link.closed.lock().unwrap() = true;
    f.send(Intent::VttRefresh);
    poll_until(&mut f, |f| !f.session.vtt_view().busy);
    assert!(
        blocked(&f).ends_with("isn't open: open it as GM, then refresh."),
        "{}",
        blocked(&f)
    );
}

#[test]
fn connections_are_added_checked_and_removed_with_their_key() {
    let mut f = Fixture::new();
    f.send(Intent::ConnOpened);
    assert_eq!(f.session.conn_view().note, "No connection yet: add one.");
    let events = f.send(Intent::ConnAdd(ConnForm::default()));
    assert_eq!(
        events,
        vec![Event::FillConnFields {
            name: "Foundry VTT".into(),
            url: String::new(),
            smaller: false
        }]
    );
    let typed = ConnForm {
        name: "Home".into(),
        url: "http://relay:3010/".into(),
        key: "secret".into(),
        smaller: true,
    };
    f.send(Intent::ConnCheck(typed.clone()));
    let view = f.session.conn_view();
    assert_eq!(view.names, ["Home"]);
    assert_eq!(view.kept, "In the password store");
    assert!(view.busy);
    poll_until(&mut f, |f| !f.session.conn_view().busy);
    assert_eq!(
        f.session.conn_view().note,
        "Connected. 1 world, 1 open: Dev (Foundry 14). Door sound previews: available."
    );
    assert_eq!(
        f.session.vtt_settings()["foundry"]["url"],
        "http://relay:3010"
    );
    // A second one of the same link gets an id and a name of its own (the
    // fields as shown go to the first one).
    let shown = ConnForm {
        key: String::new(),
        ..typed
    };
    f.send(Intent::ConnAdd(shown));
    assert_eq!(f.session.conn_view().names, ["Home", "Foundry VTT 2"]);
    let check = f.send(Intent::ConnCheck(ConnForm::default()));
    assert!(check.is_empty());
    assert_eq!(
        f.session.conn_view().note,
        "Enter the relay's address first, e.g. http://host:3010"
    );
    f.send(Intent::ConnRemove);
    assert_eq!(f.session.conn_view().names, ["Home"]);
    f.send(Intent::ConnForgetKey);
    assert_eq!(
        f.session.conn_view().note,
        "The API key was removed. Enter one to send again."
    );
    assert_eq!(f.secrets.get("foundry").unwrap(), None);
    f.send(Intent::ConnRemove);
    assert!(f.session.conn_view().names.is_empty());
    assert_eq!(f.session.vtt_targets(), ["File"]);
}
