//! Driving the real window without a display (ADR-0087), for the window
//! tests and, behind the `test-support` feature, the scenario runner in
//! `mapsloth-scenarios` (ADR-0108). The caller brings the [`Services`]:
//! this crate still names nothing but the session.
//!
//! Slint's context is per thread, but the event loop it hands work to
//! (`upgrade_in_event_loop`) can be set up only once per process. So every
//! window runs on one thread that owns the testing backend
//! ([`on_ui_thread`]).

use slint::ComponentHandle;
use std::{
    cell::RefCell,
    collections::VecDeque,
    path::PathBuf,
    sync::{
        Mutex, OnceLock,
        mpsc::{self, Sender},
    },
    thread,
};

use i_slint_backend_testing::ElementHandle;
use mapsloth_session::domain::geometry::Point;
use mapsloth_session::scenario::{self, Reply};
use mapsloth_session::{Answer, Event, ToolWheel};
use slint::platform::{PointerEventButton, update_timers_and_animations};

use crate::{
    App, Services, build,
    generated::{
        ActivityState, DocumentState, EditState, ExportState, LevelState, LibraryState, MapState,
        StatusState, ToolState,
    },
};

type Job = Box<dyn FnOnce() + Send>;
/// A job and where its outcome goes.
type Queued = (Job, Sender<thread::Result<()>>);

/// Runs `job` on the window thread and waits for it; its panic (a failed
/// assertion) comes back to the caller.
pub fn on_ui_thread(job: impl FnOnce() + Send + 'static) {
    static JOBS: OnceLock<Mutex<Sender<Queued>>> = OnceLock::new();
    let jobs = JOBS.get_or_init(|| {
        let (send, receive) = mpsc::channel::<Queued>();
        thread::Builder::new()
            .name("window-tests".into())
            .spawn(move || {
                // With an event loop: deferred work runs in `settle`.
                i_slint_backend_testing::init_integration_test_with_mock_time();
                for (job, done) in receive {
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
                    let _ = done.send(result);
                }
            })
            .expect("the window thread starts");
        Mutex::new(send)
    });
    let (done, result) = mpsc::channel();
    jobs.lock()
        .expect("no job broke the queue")
        .send((Box::new(job), done))
        .expect("the window thread runs");
    if let Err(panic) = result.recv().expect("the window thread answers") {
        std::panic::resume_unwind(panic);
    }
}

/// Runs what was handed to the event loop (e.g. a dialog opened later)
/// and the `changed` handlers, as a real event loop turn does before it
/// draws.
pub fn settle() {
    slint::quit_event_loop().expect("the testing backend has an event loop");
    slint::run_event_loop().expect("the queued work runs");
    update_timers_and_animations();
}

/// A running scenario's answers (ADR-0108): while set, the window answers
/// questions from them, never with a native dialog.
pub(crate) struct Scripted {
    /// The replies left, in order.
    replies: VecDeque<Reply>,
    /// Where files go.
    folder: PathBuf,
    /// Questions no reply answered.
    unanswered: Vec<String>,
}

thread_local! {
    static SCRIPTED: RefCell<Option<Scripted>> = const { RefCell::new(None) };
}

/// The scripted answer to `event`, if a scenario runs (`Some(None)`: it
/// had none).
pub(crate) fn scripted_answer(event: &Event) -> Option<Option<Answer>> {
    SCRIPTED.with(|s| {
        let mut s = s.borrow_mut();
        let s = s.as_mut()?;
        let answer = s
            .replies
            .front()
            .and_then(|reply| scenario::answer(*reply, event, &s.folder));
        match answer {
            Some(_) => {
                s.replies.pop_front();
            }
            None => s.unanswered.push(format!("{event:?}")),
        }
        Some(answer)
    })
}

/// The real window on the testing backend (call on [`on_ui_thread`]).
pub struct TestWindow {
    app: App,
}

impl TestWindow {
    /// The window with `services`, no map file.
    pub fn new(services: Services) -> Result<Self, String> {
        Ok(Self {
            app: build(services, None)?,
        })
    }

    /// The app behind it, for what has no driver here.
    #[cfg(test)]
    pub(crate) fn app(&self) -> &App {
        &self.app
    }

    /// From now on questions are answered from replies given to
    /// [`TestWindow::reply`], files going to `folder`.
    pub fn script_answers(&self, folder: PathBuf) {
        SCRIPTED.with(|s| {
            *s.borrow_mut() = Some(Scripted {
                replies: VecDeque::new(),
                folder,
                unanswered: Vec::new(),
            });
        });
    }

    /// The next question is answered so.
    pub fn reply(&self, reply: Reply) {
        SCRIPTED.with(|s| {
            if let Some(s) = s.borrow_mut().as_mut() {
                s.replies.push_back(reply);
            }
        });
    }

    /// Stops answering; what was left: questions nobody answered, replies
    /// nobody asked for.
    pub fn end_script(&self) -> (Vec<String>, Vec<Reply>) {
        let left = SCRIPTED.with(|s| s.borrow_mut().take());
        left.map(|s| (s.unanswered, s.replies.into()))
            .unwrap_or_default()
    }

    /// Runs a menu or palette command by name (`new-map`, `save`, `undo`, …).
    pub fn command(&self, name: &str) {
        self.app.ui.invoke_ui_command(name.into());
        settle();
    }

    /// Clicks the button labelled `label` (dialogs included).
    pub fn click(&self, label: &str) {
        ElementHandle::find_by_accessible_label(&self.app.ui, label)
            .next()
            .unwrap_or_else(|| panic!("no `{label}` button"))
            .invoke_accessible_default_action();
        settle();
    }

    /// Switches to the tool `id`, as a click in the tools dock does.
    pub fn select_tool(&self, id: &str) {
        self.app.ui.global::<ToolState>().set_current(id.into());
        self.app.ui.global::<ToolState>().invoke_switched();
        settle();
    }

    /// Enter: finishes what the tool draws.
    pub fn confirm(&self) {
        self.app.ui.global::<EditState>().invoke_confirm();
        settle();
    }

    /// Esc: cancels what the tool draws, again leaves the tool.
    pub fn cancel(&self) {
        self.app.ui.global::<EditState>().invoke_cancel();
        settle();
    }

    /// Deletes the selection (Delete).
    pub fn delete_selection(&self) {
        self.app.ui.global::<EditState>().invoke_delete();
        settle();
    }

    /// Pastes the clipboard (Ctrl+V, the cursor not over the map).
    pub fn paste(&self) {
        self.app.ui.global::<EditState>().invoke_paste();
        settle();
    }

    /// Turns the selected objects by `degrees`.
    pub fn rotate_selection(&self, degrees: f32) {
        self.app.ui.global::<EditState>().invoke_rotate(degrees);
        settle();
    }

    /// Arranges the selected objects: 0 back, 1 forward, 2 to the back,
    /// 3 to the front (the Edit menu's order).
    pub fn arrange_selection(&self, how: i32) {
        self.app.ui.global::<EditState>().invoke_arrange(how);
        settle();
    }

    /// Exports the map, as the export dialog's button does.
    pub fn export(&self) {
        self.app.ui.global::<ExportState>().invoke_run();
        settle();
    }

    /// Goes to Wall check's next finding (its text in the status bar).
    pub fn next_wall_issue(&self) {
        self.app.ui.global::<StatusState>().invoke_next_wall_issue();
        settle();
    }

    /// Fixes the current level's overlapping walls (the status bar).
    pub fn fix_overlaps(&self) {
        self.app.ui.global::<StatusState>().invoke_fix_overlaps();
        settle();
    }

    /// Removes the current level, as its settings' button does.
    pub fn remove_level(&self) {
        self.app.ui.global::<LevelState>().invoke_level_removed();
        settle();
    }

    /// Adds a layer, as the tree's + menu does.
    pub fn add_layer(&self) {
        self.app.ui.global::<LevelState>().invoke_layer_added();
        settle();
    }

    /// Removes the layer new objects go on, as its settings' button does.
    pub fn remove_layer(&self) {
        self.app.ui.global::<LevelState>().invoke_layer_removed();
        settle();
    }

    /// The name of the level shown.
    pub fn level(&self) -> String {
        self.app.ui.global::<LevelState>().get_level_name().into()
    }

    /// Imports packs, as the library's Import button does.
    pub fn import_packs(&self) {
        self.app.ui.global::<LibraryState>().invoke_import_packs();
        settle();
    }

    /// Runs what the event loop has waiting (a job's news, its poll).
    pub fn settle(&self) {
        settle();
    }

    /// Presses the button `id` in the tool's panel.
    pub fn panel_button(&self, id: &str) {
        self.app.ui.global::<ToolState>().invoke_button(id.into());
        settle();
    }

    /// Where grid point `world` is in the map area.
    pub fn screen_of(&self, world: Point) -> Point {
        let mut s = self.app.state.borrow_mut();
        let size = s.map_size;
        s.session.world_to_screen(world, size)
    }

    /// Clicks the map at `screen` with the left button.
    pub fn click_map(&self, screen: Point) {
        let (x, y) = (screen.x as f32, screen.y as f32);
        self.app
            .ui
            .global::<MapState>()
            .invoke_press(PointerEventButton::Left, x, y, false, false);
        self.app.ui.global::<MapState>().invoke_release(
            PointerEventButton::Left,
            x,
            y,
            false,
            false,
        );
        settle();
    }

    /// The mouse's Back button in the middle of the map: opens or closes
    /// the tool wheel.
    pub fn toggle_tool_wheel(&self) {
        let size = self.app.state.borrow().map_size;
        let (x, y) = (size.x as f32 / 2.0, size.y as f32 / 2.0);
        let ui = &self.app.ui;
        ui.global::<MapState>()
            .invoke_press(PointerEventButton::Back, x, y, false, false);
        ui.global::<MapState>()
            .invoke_release(PointerEventButton::Back, x, y, false, false);
        settle();
    }

    /// The open tool wheel.
    pub fn tool_wheel(&self) -> Option<ToolWheel> {
        self.app.state.borrow().session.tool_wheel()
    }

    /// The window's title (the map's, with `*` for unsaved changes).
    pub fn title(&self) -> String {
        self.app.ui.global::<DocumentState>().get_title().into()
    }

    /// The status line.
    pub fn status(&self) -> String {
        self.app.ui.global::<StatusState>().get_text().into()
    }

    /// What runs in the background, in the status bar.
    pub fn activity(&self) -> String {
        self.app.ui.global::<ActivityState>().get_summary().into()
    }
}
