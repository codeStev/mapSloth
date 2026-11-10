//! Driving adapter: Slint user interface (ADR-0015).
//!
//! Owns the window and the OpenGL context, translates input into use-case
//! calls, and lets the `Viewport` port draw the map underneath the UI.

mod edit;
mod files;
mod input;
mod render;

use std::{cell::RefCell, path::PathBuf, rc::Rc};

use mapsloth_application::{
    camera::Camera,
    document::{Document, new_scene},
    ports::{IdGenerator, SceneRepository, Viewport},
    selection::Selection,
};
use mapsloth_domain::geometry::Point;
use slint::{BackendSelector, ComponentHandle};

/// Code generated from `ui/main.slint`.
mod generated {
    #![allow(missing_docs, clippy::all, clippy::absolute_paths)]
    slint::include_modules!();
}

use generated::{MainWindow, Tool};

/// The driven ports the UI works with, provided by the composition root.
pub struct Services {
    /// Where maps are loaded from and saved to.
    pub repository: Box<dyn SceneRepository>,
    /// Source of new ids.
    pub ids: Box<dyn IdGenerator>,
    /// Draws the map.
    pub viewport: Box<dyn Viewport>,
}

/// Everything the UI callbacks share.
struct State {
    services: Services,
    document: Document,
    selection: Selection,
    /// `None` until the first frame knows the viewport size (then fitted).
    camera: Option<Camera>,
    /// Map area size in logical pixels.
    map_size: Point,
    gesture: input::Gesture,
    placed: u32,
    status: String,
}

type Shared = Rc<RefCell<State>>;

impl State {
    fn camera(&mut self) -> &mut Camera {
        let (scene_size, view) = (self.document.scene().size, self.map_size);
        self.camera
            .get_or_insert_with(|| Camera::fit(scene_size, view))
    }

    fn screen_to_world(&mut self, screen: Point) -> Point {
        let size = self.map_size;
        self.camera().screen_to_world(screen, size)
    }

    /// Replaces the document (new/open) and resets view and selection.
    fn set_document(&mut self, document: Document) {
        self.document = document;
        self.selection.clear();
        self.camera = None;
        self.gesture = input::Gesture::None;
    }

    fn selection_status(&self) -> String {
        match self.selection.ids().len() {
            0 => "Nothing selected".into(),
            1 => "1 object selected".into(),
            n => format!("{n} objects selected"),
        }
    }
}

/// Runs the application window until it's closed. Opens `open` if given.
pub fn run(services: Services, open: Option<PathBuf>) -> Result<(), String> {
    // The map underlay needs an OpenGL context (ADR-0021).
    BackendSelector::new()
        .renderer_name("femtovg".into())
        .require_opengl()
        .select()
        .map_err(|e| format!("no OpenGL-capable display backend: {e}"))?;

    let ui = MainWindow::new().map_err(|e| e.to_string())?;
    let mut services = services;
    let mut status = "Select (1): click/drag objects. Place (2): click to place. Pan (3) or right/middle drag. Scroll: zoom.".to_string();
    let document = match open {
        Some(path) => match Document::open(services.repository.as_ref(), &path) {
            Ok(doc) => {
                status = format!("Opened {}", path.display());
                doc
            }
            Err(e) => {
                files::error_dialog("Could not open map", &format!("{}: {e}", path.display()));
                Document::new(new_scene(services.ids.as_mut()))
            }
        },
        None => Document::new(new_scene(services.ids.as_mut())),
    };
    let state: Shared = Rc::new(RefCell::new(State {
        services,
        document,
        selection: Selection::default(),
        camera: None,
        map_size: Point::new(1.0, 1.0),
        gesture: input::Gesture::None,
        placed: 0,
        status,
    }));

    files::connect(&ui, &state);
    edit::connect(&ui, &state);
    input::connect(&ui, &state);
    render::connect(&ui, &state)?;
    refresh(&ui, &state.borrow());
    ui.run().map_err(|e| e.to_string())
}

/// Pushes document state into the UI and requests a redraw.
fn refresh(ui: &MainWindow, state: &State) {
    let editor = state.document.editor();
    ui.set_document_title(state.document.title().into());
    ui.set_can_undo(editor.undo_label().is_some());
    ui.set_can_redo(editor.redo_label().is_some());
    ui.set_status(state.status.clone().into());
    ui.window().request_redraw();
}

/// A zero-argument callback that needs the window and the mutable state.
fn action(
    ui: &MainWindow,
    state: &Shared,
    f: impl Fn(&MainWindow, &mut State) + 'static,
) -> impl Fn() + 'static {
    let g = with_state(ui, state, move |ui, s, ()| f(ui, s));
    move || g(())
}

/// Wraps a callback that needs the window and the mutable state, then refreshes.
fn with_state<A>(
    ui: &MainWindow,
    state: &Shared,
    f: impl Fn(&MainWindow, &mut State, A) + 'static,
) -> impl Fn(A) + 'static {
    let (weak, state) = (ui.as_weak(), state.clone());
    move |args| {
        let Some(ui) = weak.upgrade() else { return };
        let mut s = state.borrow_mut();
        f(&ui, &mut s, args);
        refresh(&ui, &s);
    }
}
