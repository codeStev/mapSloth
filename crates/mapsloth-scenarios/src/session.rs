//! The session runner: each press sent as the intent the UIs send, taps
//! at the grid points' screen positions, questions answered from the
//! scenario's replies.

use std::{collections::VecDeque, path::Path, sync::Arc};

use mapsloth_application::secrets::MemorySecretStore;
use mapsloth_session::Arrange;
use mapsloth_session::domain::geometry::Point;
use mapsloth_session::{
    Assets, Context, Event, Intent, PointerInput, Session, SessionPorts,
    app::{IdGenerator, ImageCache, SnapSettings},
    plugin_api::{PanelEvent, PointerKind, PointerPhase, ToolKey},
    scenario::{self, Reply, Scenario, Step},
};
use mapsloth_wiring::{Files, Wired, wire};

/// The map area, in logical pixels.
const VIEW: Point = Point::new(1000.0, 700.0);

/// A session wired as the apps wire it.
struct Run {
    session: Session,
    ids: Box<dyn IdGenerator>,
    assets: Assets,
}

impl Run {
    fn start(root: &Path) -> Self {
        let Wired {
            repository,
            mut ids,
            library,
            images,
            open_library,
            exporters,
            recovery,
            collections,
            packs,
            mods,
            settings: _,
            importers,
            tools,
            prefabs,
            links,
            printer,
            packager,
        } = wire(&crate::dirs(root), None, Files::default()).expect("the adapters start");
        let cache = ImageCache::new(Arc::clone(&images), 1, 64 << 20);
        let session = Session::with_new_map(
            SessionPorts {
                repository,
                recovery,
                collections,
                packs,
                mods,
                importers,
                tools,
                prefabs,
                exporters,
                open_library,
                images,
                printer,
                packager,
                links,
                secrets: Arc::new(MemorySecretStore::default()),
                services: Vec::new(),
                changed: Arc::new(|| {}),
            },
            ids.as_mut(),
        );
        Self {
            session,
            ids,
            assets: Assets::new(library, cache),
        }
    }

    fn send(&mut self, intent: Intent) -> Vec<Event> {
        let library = self.assets.library.borrow();
        let mut cx = Context {
            ids: self.ids.as_mut(),
            library: library.as_ref(),
            assets: &self.assets,
            view_size: VIEW,
            snap: SnapSettings::default(),
        };
        self.session.dispatch(intent, &mut cx);
        drop(library);
        std::iter::from_fn(|| self.session.next_event()).collect()
    }
}

/// The intents pressing `id` sends.
fn intents(id: &str) -> Vec<Intent> {
    match id {
        "new-map" => vec![Intent::NewMap(Point::new(30.0, 20.0))],
        "save" => vec![Intent::SaveMap],
        "export" => vec![Intent::Export {
            format: 0,
            images: 0,
            ppc: 100,
        }],
        "new-collection" => vec![Intent::NewCollection],
        "add-to-collection" => vec![Intent::AddOpenMapToCollection],
        "save-all" => vec![Intent::SaveAllMaps],
        "undo" => vec![Intent::Undo],
        "redo" => vec![Intent::Redo],
        "tool-wheel" => vec![Intent::ToggleToolWheel(Point::new(
            VIEW.x / 2.0,
            VIEW.y / 2.0,
        ))],
        "import-packs" => vec![Intent::ImportPacks],
        "install-mod" => vec![Intent::InstallMod],
        "done" => vec![Intent::ToolKey(ToolKey::Enter)],
        "undo-point" => vec![Intent::Delete],
        "cancel" => vec![Intent::Cancel],
        "delete" => vec![Intent::Delete],
        "duplicate" => vec![Intent::Copy { cut: false }, Intent::Paste(None)],
        "turn" => vec![Intent::Rotate(90.0)],
        "forward" => vec![Intent::Arrange(Arrange::Forward)],
        "back" => vec![Intent::Arrange(Arrange::Backward)],
        "next-wall-issue" => vec![Intent::NextWallIssue],
        "fix-overlaps" => vec![Intent::FixOverlaps],
        "add-level" => vec![Intent::AddLevel { below: false }],
        "remove-level" => vec![Intent::RemoveLevel],
        "add-layer" => vec![Intent::AddLayer],
        "remove-layer" => vec![Intent::RemoveLayer],
        other => panic!("no intent for `{other}`"),
    }
}

/// Whether an event asks something (the UIs answer those).
fn asks(event: &Event) -> bool {
    matches!(
        event,
        Event::AskPath(..)
            | Event::AskSaveChanges { .. }
            | Event::AskStopWork { .. }
            | Event::AskRemoveMod { .. }
            | Event::AskRestore { .. }
            | Event::AskShrinkMap { .. }
            | Event::AskPacks { .. }
            | Event::AskImages { .. }
            | Event::AskMaps { .. }
            | Event::AskMods { .. }
            | Event::AskInstallMod { .. }
            | Event::AskImportRestricted { .. }
            | Event::AskUpdateScene { .. }
            | Event::AskReplaceScene { .. }
            | Event::AskReplaceFiles { .. }
            | Event::AskRemoveTerrain { .. }
    )
}

/// Taps the map area at `screen`.
fn tap(r: &mut Run, screen: Point) -> Vec<Event> {
    [PointerPhase::Press, PointerPhase::Release]
        .into_iter()
        .flat_map(|phase| {
            r.send(Intent::Pointer(PointerInput {
                phase,
                screen,
                shift: false,
                ctrl: false,
                pressure: None,
                kind: PointerKind::Touch,
            }))
        })
        .collect()
}

fn run(s: &Scenario) {
    let root = tempfile::tempdir().expect("a temporary folder");
    let folder = root.path().join("maps");
    crate::prepare(&folder);
    let mut r = Run::start(root.path());
    let mut replies: VecDeque<Reply> = VecDeque::new();
    let mut status = String::new();
    // Answers what `events` ask; the status line it leaves.
    let answer_all = |r: &mut Run, events: Vec<Event>, replies: &mut VecDeque<Reply>| {
        let mut events: VecDeque<Event> = events.into();
        while let Some(event) = events.pop_front() {
            if !asks(&event) {
                continue;
            }
            let reply = replies
                .pop_front()
                .unwrap_or_else(|| panic!("{}: nobody answers {event:?}", s.name));
            let answer = scenario::answer(reply, &event, &folder)
                .unwrap_or_else(|| panic!("{}: {reply:?} doesn't answer {event:?}", s.name));
            events.extend(r.send(Intent::Answer(answer)));
        }
        r.session.take_status()
    };
    for step in &s.steps {
        match step {
            Step::Answer(reply) => replies.push_back(*reply),
            Step::Press(id) => {
                for intent in intents(id) {
                    let events = r.send(intent);
                    if let Some(said) = answer_all(&mut r, events, &mut replies) {
                        status = said;
                    }
                }
            }
            Step::Tool(id) => {
                let known = r.session.tools().iter().any(|t| &t.id == id);
                assert!(known, "{}: no tool `{id}`", s.name);
                let events = r.send(Intent::SelectTool(id.clone()));
                if let Some(said) = answer_all(&mut r, events, &mut replies) {
                    status = said;
                }
            }
            Step::Tap(points) => {
                for p in points {
                    let screen = r.session.world_to_screen(*p, VIEW);
                    let events = tap(&mut r, screen);
                    if let Some(said) = answer_all(&mut r, events, &mut replies) {
                        status = said;
                    }
                }
            }
            Step::Wheel(command) => {
                let at = scenario::wheel_entry(r.session.tool_wheel(), command)
                    .unwrap_or_else(|e| panic!("{}: {e}", s.name));
                let events = tap(&mut r, at);
                if let Some(said) = answer_all(&mut r, events, &mut replies) {
                    status = said;
                }
            }
            Step::PanelButton(id) => {
                let events = r.send(Intent::Panel(PanelEvent::Button { id: id.clone() }));
                if let Some(said) = answer_all(&mut r, events, &mut replies) {
                    status = said;
                }
            }
            Step::Expect { id, how, text } => {
                // Background jobs (an import) finish in their time: poll.
                let start = std::time::Instant::now();
                loop {
                    let shown = match *id {
                        "title" => r.session.document().title(),
                        "level" => r.session.level_fields().name,
                        "status" => status.clone(),
                        "activity" => {
                            let summary = r.session.activity_summary();
                            summary.map(|s| s.text).unwrap_or_default()
                        }
                        other => panic!("no text `{other}`"),
                    };
                    if how.fits(&shown, text) {
                        break;
                    }
                    assert!(
                        start.elapsed() < scenario::WAIT,
                        "{}: {id} shows {shown:?}, expected {how:?} {text:?}",
                        s.name
                    );
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    let events = r.send(Intent::Poll);
                    if let Some(said) = answer_all(&mut r, events, &mut replies) {
                        status = said;
                    }
                }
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
    for s in crate::all() {
        run(&s);
    }
}
