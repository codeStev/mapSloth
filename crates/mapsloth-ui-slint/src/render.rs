//! Hands the window's OpenGL context to the `Viewport` port and draws the
//! map underneath the UI every frame (ADR-0021).

use mapsloth_application::{
    art::{self, DoorPreview},
    ports::{Marks, ViewportFrame},
};
use mapsloth_domain::{color::Color as DomainColor, geometry::Point};
use slint::{ComponentHandle, GraphicsAPI, RenderingState};

use crate::{MainWindow, Shared, State, below, files::error_dialog, generated::Tokens, vsync};

pub fn connect(ui: &MainWindow, state: &Shared) -> Result<(), String> {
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
                    vsync::stop_waiting_on_wayland(&ui, get_proc_address);
                    if let Err(e) = s.services.viewport.init(get_proc_address) {
                        error_dialog(
                            "Rendering",
                            &format!("Could not set up the map renderer: {e}"),
                        );
                    }
                }
                RenderingState::BeforeRendering => draw(&ui, &mut s),
                RenderingState::RenderingTeardown => s.services.viewport.release(),
                _ => {}
            }
        })
        .map_err(|e| format!("cannot draw the map: {e:?}"))
}

/// Room (logical pixels) kept between the map area's edge and the map's.
const MAP_MARGIN: f64 = 8.0;

fn draw(ui: &MainWindow, s: &mut State) {
    let scale = ui.window().scale_factor() as f64;
    let window_h = ui.window().size().height as f64;
    let (left, top, w, h) = (
        ui.get_map_x() as f64,
        ui.get_map_y() as f64,
        ui.get_map_width() as f64,
        ui.get_map_height() as f64,
    );
    // The tool panel opening or closing moves the map area's left edge:
    // move the view with it, so the scene stays where it is on screen
    // (the panel covers its left part instead of pushing it aside) –
    // unless the map's left edge was in view and the panel would hide it.
    let moved = s.map_left.is_some_and(|old| (old - left).abs() > 0.5);
    let map_width = s.session.document().scene().size.x;
    if moved && let (Some(old), Some(camera)) = (s.map_left, s.session.camera_mut().as_mut()) {
        let shift = (left + w / 2.0) - (old + s.map_size.x / 2.0);
        camera.center.x += shift / camera.zoom;
        let width = map_width * camera.zoom;
        // Where the map's left edge is in the new map area, and was in the old one.
        let edge = w / 2.0 - camera.center.x * camera.zoom;
        let was = edge + left - old;
        if left > old && was >= 0.0 && edge < MAP_MARGIN && width + 2.0 * MAP_MARGIN <= w {
            camera.center.x -= (MAP_MARGIN - edge) / camera.zoom;
        }
    }
    s.map_left = Some(left);
    s.map_size = Point::new(w.max(1.0), h.max(1.0));
    // The first frame creates the camera; overlays placed in screen
    // coordinates (handles, note markers) need one refresh after that,
    // and after the view moved with the map area.
    let first = s.session.camera().is_none();
    let camera = *s.camera();
    if first || moved {
        crate::refresh(ui, s);
    }
    // The map area starts right of the tools and the tool panel, below the menu bar.
    let rect_px = [
        (left * scale).round() as i32,
        (window_h - (top + h) * scale).round() as i32,
        (w * scale).round() as i32,
        (h * scale).round() as i32,
    ];
    below::update(ui, s);
    let State {
        services,
        session,
        below,
        map_size,
        assets,
        vision_from,
        door_preview,
        ..
    } = s;
    // A previewed door opens and closes; then the preview ends.
    let preview = door_preview.and_then(|(door, since)| {
        art::preview_progress(since.elapsed().as_secs_f64()).map(|open| DoorPreview { door, open })
    });
    if preview.is_none() {
        *door_preview = None;
    }
    let frame = ViewportFrame {
        scene: session.document().scene(),
        scene_state: (
            session.document().generation(),
            session.document().editor().revision(),
        ),
        selection: session.selection().ids(),
        selection_state: session.selection().revision(),
        assets: assets.as_ref(),
        camera,
        size: *map_size,
        light_preview: ui.get_light_preview(),
        marks: Marks {
            walls: ui.get_show_walls(),
            lights: ui.get_show_lights(),
        },
        vision_from: vision_from.filter(|_| ui.get_vision_preview()),
        rect_px,
        underlay: below.underlay(ui.get_levels_below()),
        backdrop: {
            let c = ui.global::<Tokens>().get_ground();
            DomainColor::rgb(c.red(), c.green(), c.blue())
        },
        door_preview: preview,
    };
    if services.viewport.render(&frame) || preview.is_some() {
        ui.window().request_redraw();
    }
}
