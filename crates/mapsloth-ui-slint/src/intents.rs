//! Talking to the session (ADR-0098): intents go in with what the window
//! still owns lent as [`Context`]; questions come back as events and are
//! answered with native dialogs (`files.rs`); the active tool is mirrored
//! into the window.

use mapsloth_session::app::{SnapMode, SnapSettings};
use mapsloth_session::plugin_api::{Cursor, Handled};
use mapsloth_session::{Context, Event, Intent, Session, ViewContext};
use slint::ComponentHandle;

use crate::{
    MainWindow, State, browse, files,
    generated::{LibraryState, MapState, ToolState, ViewState},
    printers, sound, stamps, theme, vtt,
};

/// How close (logical pixels) other objects' edges attract.
const SNAP_REACH: f64 = 10.0;

/// Snapping as set in the status bar, without Ctrl.
pub fn snap(ui: &MainWindow, zoom: f64) -> SnapSettings {
    SnapSettings {
        mode: usize::try_from(ui.global::<ViewState>().get_snap_mode())
            .ok()
            .and_then(|i| SnapMode::ALL.get(i).copied())
            .unwrap_or_default(),
        objects: ui.global::<ViewState>().get_snap_objects(),
        threshold: SNAP_REACH / zoom,
    }
}

/// Runs `f` with the session and what the window lends it.
pub fn with_session<R>(
    ui: &MainWindow,
    s: &mut State,
    f: impl FnOnce(&mut Session, &mut Context) -> R,
) -> R {
    let snap = snap(ui, s.session.camera().unwrap_or_default().zoom);
    let State {
        session,
        services,
        assets,
        map_size,
        ..
    } = s;
    let library = assets.library.borrow();
    let mut cx = Context {
        ids: services.ids.as_mut(),
        library: library.as_ref(),
        assets: assets.as_ref(),
        view_size: *map_size,
        snap,
    };
    f(session, &mut cx)
}

/// Runs `f` with the session and what the window lends it to look at.
pub fn look<R>(ui: &MainWindow, s: &State, f: impl FnOnce(&Session, &ViewContext) -> R) -> R {
    let view = ViewContext {
        assets: s.assets.as_ref(),
        view_size: s.map_size,
        snap: snap(ui, s.session.camera().unwrap_or_default().zoom),
    };
    f(&s.session, &view)
}

/// Gives `intent` to the session and answers its questions until it asks
/// nothing more; then shows its status line, starts afresh in the window
/// if another map is open now, and shows the active tool.
pub fn send(ui: &MainWindow, s: &mut State, intent: Intent) -> Handled {
    let generation = s.session.document().generation();
    let handled = with_session(ui, s, |session, cx| session.dispatch(intent, cx));
    let mut stamps_tab = None;
    loop {
        let mut answer = None;
        while let Some(event) = s.session.next_event() {
            match event {
                Event::PreviewSound(sound) => sound::preview(ui, s, sound),
                Event::PrintReady(file) => printers::print(ui, file),
                Event::LibraryImported => s.assets.forget_sizes(),
                Event::ShowStamps(shown) => stamps_tab = Some(shown),
                Event::WindowCommand(name) if theme::run(ui, s, &name) => {}
                event if vtt::handle(ui, &event) => {}
                question => answer = files::show(question).or(answer),
            }
        }
        let Some(answer) = answer else { break };
        with_session(ui, s, |session, cx| {
            session.dispatch(Intent::Answer(answer), cx)
        });
    }
    s.after_session(generation);
    show_tool(ui, s);
    show_library(ui, s);
    if let Some(shown) = stamps_tab {
        stamps::show_tab(ui, s, shown);
    }
    handled
}

/// Mirrors the session's active tool into the window, if it changed.
pub fn show_tool(ui: &MainWindow, s: &mut State) {
    let tool_state = ui.global::<ToolState>();
    let active = s.session.active_tool();
    let id = active.as_ref().map(|t| t.id.clone());
    if s.hosted.shown_tool == id {
        return;
    }
    s.hosted.shown_tool.clone_from(&id);
    let Some(tool) = active else { return };
    tool_state.set_current(tool.id.as_str().into());
    let title = match tool.shortcut {
        Some(key) => format!("{} ({})", tool.name, key.to_uppercase()),
        None => tool.name.clone(),
    };
    tool_state.set_hint(tool.hint.as_str().into());
    tool_state.set_title(title.into());
    // The library's "For this tool" follows the active tool.
    ui.global::<LibraryState>()
        .set_tool_category(tool.asset_category.as_str().into());
    ui.global::<MapState>().set_cursor(match tool.cursor {
        Cursor::Default => 0,
        Cursor::Crosshair => 1,
        Cursor::Grab => 2,
    });
}

/// Shows the session's library: the asset grid (from the top after a new
/// search) and the browse tree.
fn show_library(ui: &MainWindow, s: &mut State) {
    s.grid
        .show(s.session.assets_revision(), s.session.assets_shown());
    if s.session.take_scroll_to_top() {
        ui.global::<LibraryState>().set_asset_scroll(0.0);
    }
    browse::show(s);
}

/// How long polling waits while a callback holds the state.
const BUSY_RETRY: std::time::Duration = std::time::Duration::from_millis(50);

/// The session's change signal arrives on the UI thread: take the news.
pub fn connect(ui: &MainWindow, state: &crate::Shared) {
    let (weak, state) = (ui.as_weak(), state.clone());
    ui.on_session_changed(move || poll(weak.clone(), state.clone()));
}

/// Takes the session's news now, or a little later while a callback holds
/// the state (a native dialog runs a nested event loop, for instance).
fn poll(weak: slint::Weak<MainWindow>, state: crate::Shared) {
    let Some(ui) = weak.upgrade() else { return };
    let Ok(mut s) = state.try_borrow_mut() else {
        slint::Timer::single_shot(BUSY_RETRY, move || poll(weak, state));
        return;
    };
    send(&ui, &mut s, Intent::Poll);
    files::close_if_allowed(&ui, &mut s);
    crate::refresh(&ui, &s);
}
