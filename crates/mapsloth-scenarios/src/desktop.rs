//! The desktop runner: the real window on Slint's testing backend
//! (ADR-0087), each step done as a user of the desktop does it, questions
//! answered from the scenario's replies instead of native dialogs.
//! `xtask parity` checks that every element has an arm here.

use std::sync::Arc;

use mapsloth_application::{
    ports::{Viewport, ViewportError, ViewportFrame},
    secrets::MemorySecretStore,
};
use mapsloth_session::domain::geometry::Point;
use mapsloth_session::scenario::{self, Scenario, Step};
use mapsloth_ui_slint::{
    Services,
    testing::{TestWindow, on_ui_thread},
};
use mapsloth_wiring::{Files, Wired, wire};

/// The window draws nothing here (no OpenGL).
struct NoViewport;

impl Viewport for NoViewport {
    fn init(
        &mut self,
        _: &dyn Fn(&std::ffi::CStr) -> *const std::ffi::c_void,
    ) -> Result<(), ViewportError> {
        Ok(())
    }
    fn render(&mut self, _: &ViewportFrame) -> bool {
        false
    }
    fn release(&mut self) {}
}

/// The desktop's services as `mapsloth-app` wires them, without GL, MCP
/// or the system's password store.
fn services(root: &std::path::Path) -> Services {
    let Wired {
        repository,
        ids,
        library,
        images,
        open_library,
        exporters,
        recovery,
        collections,
        packs,
        mods,
        settings,
        importers,
        tools,
        prefabs,
        links,
        printer,
        packager,
    } = wire(&crate::dirs(root), None, Files::default()).expect("the adapters start");
    Services {
        repository,
        ids,
        viewport: Box::new(NoViewport),
        library,
        images,
        open_library,
        recovery,
        collections,
        packs,
        mods,
        tools,
        prefabs,
        services: Vec::new(),
        themes_dir: None,
        importers,
        settings,
        exporters,
        links,
        secrets: Some(Arc::new(MemorySecretStore::default())),
        printer,
        packager,
    }
}

/// Presses the element `id` as a user of the desktop does.
fn press(w: &TestWindow, id: &str) {
    match id {
        // File → New map… opens the size popup; Create makes the map.
        "new-map" => {
            w.command("new-map");
            w.click("Create");
        }
        "save" => w.command("save"),
        "export" => w.export(),
        "undo" => w.command("undo"),
        "redo" => w.command("redo"),
        // Enter, Backspace and Esc.
        "done" => w.confirm(),
        "undo-point" => w.delete_selection(),
        "cancel" => w.cancel(),
        // The library's Import button.
        "import-packs" => w.import_packs(),
        // Mods › Installed mods…, Install mods….
        "install-mod" => {
            w.command("mods");
            w.click("Install mods…");
        }
        // The mouse's Back button (ADR-0105).
        "tool-wheel" => w.toggle_tool_wheel(),
        // The Edit menu's and the inspector's actions.
        "delete" => w.delete_selection(),
        "duplicate" => {
            w.command("copy");
            w.paste();
        }
        "turn" => w.rotate_selection(90.0),
        "forward" => w.arrange_selection(1),
        "back" => w.arrange_selection(0),
        // The status bar's Wall check.
        "next-wall-issue" => w.next_wall_issue(),
        "fix-overlaps" => w.fix_overlaps(),
        // The File menu's entries (ADR-0119).
        "new-collection" => w.command("new-collection"),
        "add-to-collection" => w.command("add-to-collection"),
        "save-all" => w.command("save-all"),
        // The command palette's entry, the tree's + menu and the buttons
        // in the level's and the layer's settings.
        "add-level" => w.command("add-level"),
        "remove-level" => w.remove_level(),
        "add-layer" => w.add_layer(),
        "remove-layer" => w.remove_layer(),
        other => panic!("the desktop driver can't press `{other}`"),
    }
}

/// Taps `element` at grid `points`.
fn tap(w: &TestWindow, element: &str, points: &[Point]) {
    match element {
        "map" => {
            for p in points {
                w.click_map(w.screen_of(*p));
            }
        }
        other => panic!("the desktop driver can't tap `{other}`"),
    }
}

/// What the text element `id` shows.
fn text(w: &TestWindow, id: &str) -> String {
    match id {
        "title" => w.title(),
        "level" => w.level(),
        "status" => w.status(),
        "activity" => w.activity(),
        other => panic!("the desktop driver can't read `{other}`"),
    }
}

fn run(s: Scenario) {
    on_ui_thread(move || {
        let root = tempfile::tempdir().expect("a temporary folder");
        let w = TestWindow::new(services(root.path())).expect("the window builds");
        let folder = root.path().join("maps");
        crate::prepare(&folder);
        w.script_answers(folder);
        for step in &s.steps {
            match step {
                Step::Answer(reply) => w.reply(*reply),
                Step::Press(id) => press(&w, id),
                Step::Tool(id) => w.select_tool(id),
                Step::Tap(points) => tap(&w, "map", points),
                Step::Wheel(command) => {
                    let at = scenario::wheel_entry(w.tool_wheel(), command)
                        .unwrap_or_else(|e| panic!("{}: {e}", s.name));
                    w.click_map(at);
                }
                Step::PanelButton(id) => w.panel_button(id),
                Step::Expect {
                    id,
                    how,
                    text: expected,
                } => {
                    // Background jobs (an import) finish in their time.
                    let start = std::time::Instant::now();
                    loop {
                        let shown = text(&w, id);
                        if how.fits(&shown, expected) {
                            break;
                        }
                        assert!(
                            start.elapsed() < scenario::WAIT,
                            "{}: {id} shows {shown:?}, expected {how:?} {expected:?}",
                            s.name
                        );
                        std::thread::sleep(std::time::Duration::from_millis(20));
                        w.settle();
                    }
                }
            }
        }
        let (unanswered, left) = w.end_script();
        assert!(
            unanswered.is_empty(),
            "{}: nobody answers {unanswered:?}",
            s.name
        );
        assert!(
            left.is_empty(),
            "{}: answers nobody asked for: {left:?}",
            s.name
        );
    });
}

#[test]
fn every_scenario_runs_on_the_desktop() {
    for s in crate::all() {
        run(s);
    }
}
