//! Scenarios of service plugins, the Wall check and portals.

use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Arc, Mutex},
};

use mapsloth_application::{
    document::{self, Document, new_scene},
    doors::{self, DoorLook},
    notes, portals,
    ports::SequentialIdGenerator,
    walls::{self, WallSnap},
};
use mapsloth_domain::{
    color::Appearance,
    door::DoorKind,
    geometry::{Point, Rect, Transform},
    id::PortalId,
    scene::ContentHash,
    wall::Blocking,
};
use mapsloth_plugin_api::{Host, Service, ServiceError, ToolSettings};

use crate::{Answer, Event, Intent, SaveChoice, tests::Fixture};

fn status(f: &mut Fixture) -> String {
    f.session.take_status().unwrap_or_default()
}

/// A service that keeps the host it was started with.
struct Keeper(Arc<Mutex<Option<Host>>>);

impl Service for Keeper {
    fn id(&self) -> &str {
        "keeper"
    }
    fn name(&self) -> &str {
        "Keeper"
    }
    fn start(&mut self, host: Host) -> Result<String, ServiceError> {
        *self.0.lock().unwrap() = Some(host);
        Ok("Keeper started".into())
    }
    fn stop(&mut self) {
        self.0.lock().unwrap().take();
    }
    fn settings(&self) -> ToolSettings {
        ToolSettings::from([("port".to_string(), "7351".to_string())])
    }
}

/// Polls until `done` holds.
fn poll_until(f: &mut Fixture, done: impl Fn() -> bool) {
    for _ in 0..1000 {
        f.send(Intent::Poll);
        if done() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("never happened");
}

#[test]
fn an_enabled_service_starts_and_edits_the_map_through_the_session() {
    let host = Arc::new(Mutex::new(None));
    let mut f = Fixture::with_services(vec![Box::new(Keeper(Arc::clone(&host)))]);
    assert!(!f.session.service_rows()[0].on);
    let mut settings = BTreeMap::new();
    settings.insert(
        "keeper".to_string(),
        ToolSettings::from([("enabled".to_string(), "true".to_string())]),
    );
    f.session.restore_services(&settings);
    assert!(f.session.service_rows()[0].on);
    assert_eq!(status(&mut f), "Keeper started");
    // A call from the service's thread runs when the UI polls.
    let service = host.lock().unwrap().clone().unwrap();
    let call = std::thread::spawn(move || {
        service
            .call(|cx| {
                let asset = ContentHash::parse(&format!("sha256-{}", "a".repeat(64))).unwrap();
                let layer = cx.target_layer.unwrap();
                let placed = document::place_object(
                    cx.editor,
                    cx.ids,
                    layer,
                    asset,
                    Transform::at(Point::new(2.0, 2.0)),
                    Appearance::default(),
                );
                *cx.status = "Placed by the service".into();
                placed.is_ok()
            })
            .unwrap()
    });
    poll_until(&mut f, || call.is_finished());
    assert!(call.join().unwrap());
    assert_eq!(f.session.document().scene().objects.len(), 1);
    assert_eq!(status(&mut f), "Placed by the service");
    // File actions: the map's state.
    let service = host.lock().unwrap().clone().unwrap();
    let title = std::thread::spawn(move || service.call_documents(|d| d.state().title).unwrap());
    poll_until(&mut f, || title.is_finished());
    assert_eq!(title.join().unwrap(), "Untitled map");
    // Switched off: stopped, and kept off in the settings.
    f.send(Intent::ToggleService("keeper".into()));
    assert_eq!(status(&mut f), "Keeper stopped");
    assert!(host.lock().unwrap().is_none());
    let saved = f.session.service_settings();
    assert_eq!(saved["keeper"]["enabled"], "false");
    assert_eq!(saved["keeper"]["port"], "7351");
    f.send(Intent::ToggleService("keeper".into()));
    assert!(f.session.service_rows()[0].on);
    f.session.stop_services();
    assert!(!f.session.service_rows()[0].on);
}

fn wall(f: &mut Fixture, from: (f64, f64), to: (f64, f64)) {
    let points = [
        WallSnap::Grid(Point::new(from.0, from.1)),
        WallSnap::Grid(Point::new(to.0, to.1)),
    ];
    let editor = f.session.document_mut().editor_mut();
    walls::add_wall(editor, &mut f.ids, &points, Blocking::default()).unwrap();
}

#[test]
fn the_wall_check_marks_overlaps_and_narrow_doors_and_goes_round_them() {
    let mut f = Fixture::new();
    assert_eq!(f.send(Intent::NextWallIssue), vec![]);
    assert_eq!(status(&mut f), "No wall issues");
    wall(&mut f, (1.0, 1.0), (6.0, 1.0));
    wall(&mut f, (1.0, 1.0), (6.0, 1.0));
    wall(&mut f, (1.0, 5.0), (9.0, 5.0));
    let editor = f.session.document_mut().editor_mut();
    doors::place_door(
        editor,
        &mut f.ids,
        Point::new(5.0, 5.0),
        0.5,
        0.5,
        DoorKind::Door,
        DoorLook::default(),
    )
    .unwrap()
    .unwrap();
    let issues = f.session.wall_issues();
    assert_eq!(issues.overlaps.len(), 1);
    assert_eq!(issues.narrow.len(), 1);
    assert_eq!(issues.narrow[0].label, "2.5 ft");
    assert_eq!(
        issues.summary,
        "1 overlapping walls · 1 door narrower than a cell"
    );
    f.send(Intent::NextWallIssue);
    assert_eq!(status(&mut f), "Issue 1 of 2: Overlapping wall");
    f.send(Intent::NextWallIssue);
    assert_eq!(status(&mut f), "Issue 2 of 2: Door 0.50 cells wide");
    assert_eq!(f.session.wall_issues().current, Some(Point::new(5.0, 5.0)));
    assert_eq!(f.session.camera().unwrap().center, Point::new(5.0, 5.0));
    f.send(Intent::FixOverlaps);
    assert!(status(&mut f).starts_with("Removed 1 overlapping wall pieces"));
    assert!(f.session.wall_issues().overlaps.is_empty());
}

fn portal(f: &mut Fixture, area: Rect, to: Option<Rect>) -> PortalId {
    let level = f.session.document().scene().level.id;
    let editor = f.session.document_mut().editor_mut();
    portals::add_portal(editor, &mut f.ids, area, level, to).unwrap()
}

fn rect(x: f64, y: f64) -> Rect {
    Rect {
        min: Point::new(x, y),
        max: Point::new(x + 1.0, y + 1.0),
    }
}

#[test]
fn a_portal_on_the_same_map_shows_its_link_and_follows_to_its_target() {
    let mut f = Fixture::new();
    let id = portal(&mut f, rect(1.0, 1.0), Some(rect(8.0, 8.0)));
    let view = f.session.portal_view();
    assert_eq!(view.markers.len(), 2);
    assert_eq!(view.markers[1].label, "Portal 1 (target)");
    assert_eq!(view.links.len(), 1);
    assert!(!view.selected);
    f.session.selection_mut().set_portal(Some(id));
    let view = f.session.portal_view();
    assert!(view.selected);
    assert_eq!(view.target, "Leads to the other area on this map");
    f.send(Intent::PortalFollow);
    assert_eq!(status(&mut f), "Portal 1: target area");
    assert_eq!(f.session.camera().unwrap().center, Point::new(8.5, 8.5));
    // An unlinked one says so.
    let lone = portal(&mut f, rect(3.0, 3.0), None);
    f.session.selection_mut().set_portal(Some(lone));
    f.send(Intent::PortalFollow);
    assert_eq!(status(&mut f), "This portal isn't linked yet");
}

#[test]
fn notes_are_marked_with_their_keys_while_the_marks_show() {
    let mut f = Fixture::new();
    assert!(f.session.note_marks(true).is_empty());
    let editor = f.session.document_mut().editor_mut();
    let id = notes::place_note(editor, &mut f.ids, Point::new(3.0, 2.0)).unwrap();
    let marks = f.session.note_marks(true);
    assert_eq!(marks.len(), 1);
    assert_eq!(
        (marks[0].at, marks[0].key.as_str()),
        (Point::new(3.0, 2.0), "1")
    );
    assert!(!marks[0].selected);
    f.session.selection_mut().set_note(Some(id));
    assert!(f.session.note_marks(true)[0].selected);
    assert!(
        f.session.note_marks(false).is_empty(),
        "hidden with the marks"
    );
}

#[test]
fn a_portal_links_to_another_map_and_follows_into_it() {
    let mut f = Fixture::new();
    // The other map, with a portal to link to.
    let mut ids = SequentialIdGenerator::default();
    let mut other = new_scene(&mut ids);
    other.name = "Cellar".into();
    let mut doc = Document::new(other);
    let level = doc.scene().level.id;
    portals::add_portal(doc.editor_mut(), &mut ids, rect(4.0, 4.0), level, None).unwrap();
    let other = doc.scene().clone();
    f.save_map(&other, Path::new("/maps/cellar.slothmap"));
    f.session
        .save_to(Some(Path::new("/maps/hall.slothmap")))
        .unwrap();
    let id = portal(&mut f, rect(1.0, 1.0), None);
    f.session.selection_mut().set_portal(Some(id));
    let asked = f.send(Intent::PortalChooseMap);
    assert!(matches!(asked.as_slice(), [Event::AskPath(_)]));
    f.send(Intent::Answer(Answer::Path(Some(
        "/maps/cellar.slothmap".into(),
    ))));
    assert_eq!(status(&mut f), "Pick the target in “Cellar” and press Link");
    assert_eq!(f.session.portal_view().link_choices, ["Portal 1"]);
    f.send(Intent::PortalLink(0));
    assert_eq!(status(&mut f), "Linked to “Cellar”");
    assert_eq!(
        f.session.portal_view().target,
        "Leads to “Cellar – Portal 1” in cellar.slothmap"
    );
    // Following asks about the unsaved link first, then opens the cellar.
    let asked = f.send(Intent::PortalFollow);
    assert!(
        matches!(asked.as_slice(), [Event::AskSaveChanges { .. }]),
        "{asked:?}"
    );
    f.send(Intent::Answer(Answer::SaveChanges(SaveChoice::Discard)));
    assert_eq!(f.session.document().scene().name, "Cellar");
    assert!(
        f.session.selection().portal().is_some(),
        "its portal selected"
    );
    assert_eq!(f.session.camera().unwrap().center, Point::new(4.5, 4.5));
    let opened = Path::new("/maps").join("cellar.slothmap");
    assert_eq!(
        status(&mut f),
        format!("Opened {} at the linked portal", opened.display())
    );
}
