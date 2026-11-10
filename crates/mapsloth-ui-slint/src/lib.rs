//! Driving adapter: Slint user interface (ADR-0015).
//!
//! Owns the window and the OpenGL context, translates input into use-case
//! calls, and lets the `Viewport` port draw the map underneath the UI.

use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
};

use mapsloth_application::{
    camera::Camera,
    document::{Document, SaveError, new_scene},
    ports::{IdGenerator, SceneRepository, Viewport, ViewportFrame},
};
use mapsloth_domain::{geometry::Point, scene::ContentHash};
use rfd::{FileDialog, MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use slint::platform::PointerEventButton;
use slint::{BackendSelector, CloseRequestResponse, ComponentHandle, GraphicsAPI, RenderingState};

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

/// A drag of more than this many logical pixels is a pan, not a click.
const CLICK_SLOP: f64 = 4.0;
const FILE_FILTER: (&str, &[&str]) = ("MapSloth map", &["slothmap"]);

enum Gesture {
    None,
    /// A button is down; becomes a pan once it moves beyond [`CLICK_SLOP`].
    Pressed {
        button: PointerEventButton,
        start: Point,
        last: Point,
        panning: bool,
    },
}

struct State {
    services: Services,
    document: Document,
    /// `None` until the first frame knows the viewport size (then fitted).
    camera: Option<Camera>,
    map_size: Point,
    gesture: Gesture,
    placed: u32,
    status: String,
}

impl State {
    fn camera(&mut self) -> &mut Camera {
        let (scene_size, view) = (self.document.scene().size, self.map_size);
        self.camera
            .get_or_insert_with(|| Camera::fit(scene_size, view))
    }

    /// A distinct synthetic asset per placement, until the asset browser (M2).
    fn next_placeholder_asset(&mut self) -> ContentHash {
        self.placed += 1;
        let spread = (self.placed as u128).wrapping_mul(0x9E37_79B9_7F4A_7C15_F39C_C060_5CED_C835);
        ContentHash::parse(&format!("sha256-{spread:032x}{:032x}", self.placed)).expect("valid hex")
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
    let mut status =
        "New map. Place tool (2): click to place. Pan tool (1) or right/middle drag: pan. Scroll: zoom."
            .to_string();
    let document = match open {
        Some(path) => match Document::open(services.repository.as_ref(), &path) {
            Ok(doc) => {
                status = format!("Opened {}", path.display());
                doc
            }
            Err(e) => {
                error_dialog("Could not open map", &format!("{}: {e}", path.display()));
                Document::new(new_scene(services.ids.as_mut()))
            }
        },
        None => Document::new(new_scene(services.ids.as_mut())),
    };
    let state = Rc::new(RefCell::new(State {
        services,
        document,
        camera: None,
        map_size: Point::new(1.0, 1.0),
        gesture: Gesture::None,
        placed: 0,
        status,
    }));

    connect_file_actions(&ui, &state);
    connect_edit_actions(&ui, &state);
    connect_map_input(&ui, &state);
    connect_rendering(&ui, &state)?;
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

fn error_dialog(title: &str, message: &str) {
    MessageDialog::new()
        .set_level(MessageLevel::Error)
        .set_title(title)
        .set_description(message)
        .show();
}

/// Asks to save unsaved changes. Returns `false` if the user cancelled.
fn confirm_discard(state: &mut State) -> bool {
    if !state.document.is_dirty() {
        return true;
    }
    let answer = MessageDialog::new()
        .set_level(MessageLevel::Warning)
        .set_title("Unsaved changes")
        .set_description(format!(
            "Save changes to “{}” first?",
            state.document.title().trim_end_matches(" *")
        ))
        .set_buttons(MessageButtons::YesNoCancel)
        .show();
    match answer {
        MessageDialogResult::Yes => save(state, false),
        MessageDialogResult::No => true,
        _ => false,
    }
}

/// Saves the document, asking for a path if needed. Returns `true` on success.
fn save(state: &mut State, ask_path: bool) -> bool {
    let State {
        services,
        document,
        status,
        ..
    } = state;
    let repo = services.repository.as_ref();
    let result = match (ask_path, document.path().map(Path::to_path_buf)) {
        (false, Some(_)) => document.save(repo).map_err(|e| match e {
            SaveError::Repository(e) => e.to_string(),
            SaveError::NoPath => "no file name".into(),
        }),
        _ => {
            let name = format!("{}.slothmap", document.title().trim_end_matches(" *"));
            let Some(mut path) = FileDialog::new()
                .add_filter(FILE_FILTER.0, FILE_FILTER.1)
                .set_file_name(name)
                .save_file()
            else {
                return false;
            };
            if path.extension().is_none() {
                path.set_extension("slothmap");
            }
            document.save_as(repo, &path).map_err(|e| e.to_string())
        }
    };
    match result {
        Ok(()) => {
            *status = format!(
                "Saved to {}",
                document
                    .path()
                    .map(Path::display)
                    .map(|d| d.to_string())
                    .unwrap_or_default()
            );
            true
        }
        Err(e) => {
            error_dialog("Could not save map", &e);
            false
        }
    }
}

fn connect_file_actions(ui: &MainWindow, state: &Rc<RefCell<State>>) {
    let action = |f: fn(&mut State)| {
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let Some(ui) = weak.upgrade() else { return };
            f(&mut state.borrow_mut());
            refresh(&ui, &state.borrow());
        }
    };
    ui.on_new_map(action(|s| {
        if confirm_discard(s) {
            s.document = Document::new(new_scene(s.services.ids.as_mut()));
            s.camera = None;
            s.status = "New map".into();
        }
    }));
    ui.on_open_map(action(|s| {
        if !confirm_discard(s) {
            return;
        }
        let Some(path) = FileDialog::new()
            .add_filter(FILE_FILTER.0, FILE_FILTER.1)
            .pick_file()
        else {
            return;
        };
        match Document::open(s.services.repository.as_ref(), &path) {
            Ok(doc) => {
                s.document = doc;
                s.camera = None;
                s.status = format!("Opened {}", path.display());
            }
            Err(e) => error_dialog("Could not open map", &format!("{}: {e}", path.display())),
        }
    }));
    ui.on_save_map(action(|s| {
        save(s, false);
    }));
    ui.on_save_map_as(action(|s| {
        save(s, true);
    }));

    let state = state.clone();
    ui.window().on_close_requested(move || {
        if confirm_discard(&mut state.borrow_mut()) {
            CloseRequestResponse::HideWindow
        } else {
            CloseRequestResponse::KeepWindowShown
        }
    });
}

fn connect_edit_actions(ui: &MainWindow, state: &Rc<RefCell<State>>) {
    let step = |redo: bool| {
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let mut s = state.borrow_mut();
            let editor = s.document.editor_mut();
            let label = if redo {
                editor.redo_label()
            } else {
                editor.undo_label()
            };
            let result = if redo { editor.redo() } else { editor.undo() };
            s.status = match (result, label) {
                (Ok(true), Some(label)) => {
                    format!("{} {label}", if redo { "Redid" } else { "Undid" })
                }
                (Ok(_), _) => format!("Nothing to {}", if redo { "redo" } else { "undo" }),
                (Err(e), _) => format!("Could not {}: {e}", if redo { "redo" } else { "undo" }),
            };
            refresh(&ui, &s);
        }
    };
    ui.on_undo(step(false));
    ui.on_redo(step(true));

    let (weak, state) = (ui.as_weak(), state.clone());
    ui.on_fit_view(move || {
        let Some(ui) = weak.upgrade() else { return };
        let mut s = state.borrow_mut();
        s.camera = None;
        refresh(&ui, &s);
    });
}

fn connect_map_input(ui: &MainWindow, state: &Rc<RefCell<State>>) {
    let (weak, st) = (ui.as_weak(), state.clone());
    ui.on_map_press(move |button, x, y| {
        let p = Point::new(x as f64, y as f64);
        st.borrow_mut().gesture = Gesture::Pressed {
            button,
            start: p,
            last: p,
            panning: false,
        };
        if let Some(ui) = weak.upgrade() {
            ui.window().request_redraw();
        }
    });

    let (weak, st) = (ui.as_weak(), state.clone());
    ui.on_map_move(move |x, y| {
        let Some(ui) = weak.upgrade() else { return };
        let p = Point::new(x as f64, y as f64);
        let mut s = st.borrow_mut();
        let pan_tool = ui.get_tool() == Tool::Pan;
        let mut pan = None;
        if let Gesture::Pressed {
            button,
            start,
            last,
            panning,
        } = &mut s.gesture
        {
            let may_pan = *button != PointerEventButton::Left || pan_tool;
            if may_pan && !*panning && ((p.x - start.x).hypot(p.y - start.y) > CLICK_SLOP) {
                *panning = true;
            }
            if *panning {
                pan = Some((p.x - last.x, p.y - last.y));
            }
            *last = p;
        }
        if let Some((dx, dy)) = pan {
            s.camera().pan_by(dx, dy);
        }
        let size = s.map_size;
        let world = s.camera().screen_to_world(p, size);
        ui.set_cursor_position(format!("x {:.1}  y {:.1}", world.x, world.y).into());
        ui.window().request_redraw();
    });

    let (weak, st) = (ui.as_weak(), state.clone());
    ui.on_map_release(move |button, x, y| {
        let Some(ui) = weak.upgrade() else { return };
        let mut s = st.borrow_mut();
        let gesture = std::mem::replace(&mut s.gesture, Gesture::None);
        let clicked = matches!(gesture, Gesture::Pressed { panning: false, .. });
        if clicked && button == PointerEventButton::Left && ui.get_tool() == Tool::Place {
            let size = s.map_size;
            let world = s
                .camera()
                .screen_to_world(Point::new(x as f64, y as f64), size);
            let asset = s.next_placeholder_asset();
            let State {
                services, document, ..
            } = &mut *s;
            s.status = match document.place_object(services.ids.as_mut(), asset, world) {
                Ok(_) => format!("Placed object at x {:.1}, y {:.1}", world.x, world.y),
                Err(e) => format!("Could not place object: {e}"),
            };
        }
        refresh(&ui, &s);
    });

    let (weak, st) = (ui.as_weak(), state.clone());
    ui.on_map_zoom(move |x, y, delta| {
        let Some(ui) = weak.upgrade() else { return };
        let mut s = st.borrow_mut();
        let size = s.map_size;
        s.camera().zoom_at(
            Point::new(x as f64, y as f64),
            size,
            (delta as f64 * 0.0015).exp(),
        );
        ui.window().request_redraw();
    });
}

fn connect_rendering(ui: &MainWindow, state: &Rc<RefCell<State>>) -> Result<(), String> {
    let (weak, state) = (ui.as_weak(), state.clone());
    ui.window()
        .set_rendering_notifier(move |rendering, api| {
            let Some(ui) = weak.upgrade() else { return };
            let mut s = state.borrow_mut();
            match rendering {
                RenderingState::RenderingSetup => {
                    let GraphicsAPI::NativeOpenGL { get_proc_address } = api else {
                        error_dialog(
                            "Rendering",
                            "MapSloth needs OpenGL, but the window has no OpenGL context.",
                        );
                        return;
                    };
                    if let Err(e) = s.services.viewport.init(get_proc_address) {
                        error_dialog(
                            "Rendering",
                            &format!("Could not set up the map renderer: {e}"),
                        );
                    }
                }
                RenderingState::BeforeRendering => {
                    let scale = ui.window().scale_factor() as f64;
                    let window_h = ui.window().size().height as f64;
                    let (top, w, h) = (
                        ui.get_map_y() as f64,
                        ui.get_map_width() as f64,
                        ui.get_map_height() as f64,
                    );
                    s.map_size = Point::new(w.max(1.0), h.max(1.0));
                    let camera = *s.camera();
                    let rect_px = [
                        0,
                        (window_h - (top + h) * scale).round() as i32,
                        (w * scale).round() as i32,
                        (h * scale).round() as i32,
                    ];
                    let State {
                        services,
                        document,
                        map_size,
                        ..
                    } = &mut *s;
                    let frame = ViewportFrame {
                        scene: document.scene(),
                        scene_state: (document.generation(), document.editor().revision()),
                        camera,
                        size: *map_size,
                        rect_px,
                    };
                    services.viewport.render(&frame);
                }
                RenderingState::RenderingTeardown => s.services.viewport.release(),
                _ => {}
            }
        })
        .map_err(|e| format!("cannot draw the map: {e:?}"))
}
