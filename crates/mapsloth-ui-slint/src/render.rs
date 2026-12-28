//! Hands the window's OpenGL context to the `Viewport` port and draws the
//! map underneath the UI every frame (ADR-0021).

use mapsloth_session::{
    FrameInputs,
    domain::{color::Color as DomainColor, geometry::Point},
};
use slint::{ComponentHandle, GraphicsAPI, RenderingState};

use crate::{
    MainWindow, Shared, State,
    files::error_dialog,
    generated::{Tokens, ViewState},
    vsync,
};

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
    // the session keeps the map where it is on screen.
    let moved = s.map_left.is_some_and(|old| (old - left).abs() > 0.5);
    if let (true, Some(old)) = (moved, s.map_left) {
        s.session.map_area_moved(old, s.map_size.x, left, w);
    }
    s.map_left = Some(left);
    let size = Point::new(w.max(1.0), h.max(1.0));
    let resized = size != s.map_size;
    s.map_size = size;
    // The first frame creates the camera; overlays placed in screen
    // coordinates (handles, note markers) need one refresh after that,
    // and after the map area moved or changed its size.
    let first = s.session.camera().is_none();
    let _ = s.camera();
    if first || moved || resized {
        crate::refresh(ui, s);
    }
    // The map area starts right of the tools and the tool panel, below the menu bar.
    let rect_px = [
        (left * scale).round() as i32,
        (window_h - (top + h) * scale).round() as i32,
        (w * scale).round() as i32,
        (h * scale).round() as i32,
    ];
    let ground = ui.global::<Tokens>().get_ground();
    let inputs = FrameInputs {
        rect_px,
        view_size: s.map_size,
        light_preview: ui.global::<ViewState>().get_light_preview(),
        marks: s.session.marks(ui.global::<ViewState>().get_editor_marks()),
        vision_from: s
            .vision_from
            .filter(|_| ui.global::<ViewState>().get_vision_preview()),
        levels_below: ui.global::<ViewState>().get_levels_below(),
        backdrop: DomainColor::rgb(ground.red(), ground.green(), ground.blue()),
    };
    let State {
        services,
        session,
        assets,
        ..
    } = s;
    if session.draw(services.viewport.as_mut(), inputs, assets.as_ref()) {
        ui.window().request_redraw();
    }
}
