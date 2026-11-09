//! Render benchmark: Slint 1.18, idiomatic retained mode.
//!
//! All sprites, lights and walls live in static models in world units; only
//! the camera properties change per frame and bindings place the elements.
//! Renderer is chosen at runtime: SLINT_BACKEND=winit-femtovg (default) or
//! SLINT_BACKEND=winit-skia.

use std::{cell::RefCell, rc::Rc, time::{Duration, Instant}};

use bench_common::{Atlas, Driver, Tick};
use slint::{ModelRc, SharedPixelBuffer, Timer, TimerMode, VecModel};

slint::slint! {
    export struct SpriteData { x: float, y: float, size: float, rot: float, tex: int }
    export struct LightData { x: float, y: float, r: float }

    export component MapWindow inherits Window {
        preferred-width: 1600px;
        preferred-height: 900px;
        background: underlay ? transparent : #1e2a1e;
        in property <[SpriteData]> sprites;
        in property <[LightData]> lights;
        in property <[image]> textures;
        in property <string> walls;
        in property <float> cam-x;
        in property <float> cam-y;
        in property <float> zoom: 4.5;
        in property <string> hud;
        in property <bool> underlay;
        property <float> half-w: root.width / 1px / 2;
        property <float> half-h: root.height / 1px / 2;

        for s in sprites: Image {
            x: (half-w + (s.x - s.size / 2 - cam-x) * zoom) * 1px;
            y: (half-h + (s.y - s.size / 2 - cam-y) * zoom) * 1px;
            width: s.size * zoom * 1px;
            height: s.size * zoom * 1px;
            source: textures[s.tex];
            transform-rotation: s.rot * 1deg;
        }

        Path {
            x: 0; y: 0; width: 100%; height: 100%;
            viewbox-x: cam-x - half-w / zoom;
            viewbox-y: cam-y - half-h / zoom;
            viewbox-width: 2 * half-w / zoom;
            viewbox-height: 2 * half-h / zoom;
            commands: walls;
            stroke: #2b2b2b;
            stroke-width: max(1px, 0.15 * zoom * 1px);
        }

        for l in lights: Rectangle {
            x: (half-w + (l.x - l.r - cam-x) * zoom) * 1px;
            y: (half-h + (l.y - l.r - cam-y) * zoom) * 1px;
            width: 2 * l.r * zoom * 1px;
            height: self.width;
            border-radius: self.width / 2;
            background: @radial-gradient(circle, #ffbe5a50 0%, #ffbe5a00 100%);
        }

        Text {
            x: 8px; y: 8px;
            text: hud;
            color: white;
        }
    }
}

fn main() -> Result<(), slint::PlatformError> {
    // The GL underlay needs an OpenGL renderer; Skia (Vulkan) would leave the
    // transparent window see-through.
    if std::env::var("MODE").as_deref() == Ok("gl") && std::env::var_os("SLINT_BACKEND").is_none() {
        // SAFETY: single-threaded at this point.
        unsafe { std::env::set_var("SLINT_BACKEND", "winit-femtovg") };
    }
    let scene = Rc::new(bench_common::standard_scene());
    let atlas = Atlas::from_env();
    let ui = MapWindow::new()?;

    // One image per texture: with atlas pages + source-clip, Slint ran out of
    // memory (see README).
    let textures: Vec<slint::Image> = atlas
        .regions
        .iter()
        .map(|r| {
            let [x, y, w, h] = r.px;
            let tile = bench_common::image::imageops::crop_imm(&atlas.pages[r.page as usize], x, y, w, h).to_image();
            slint::Image::from_rgba8(SharedPixelBuffer::clone_from_slice(tile.as_raw(), w, h))
        })
        .collect();
    let sprites: Vec<SpriteData> = scene
        .sprites
        .iter()
        .map(|s| SpriteData {
            x: s.x,
            y: s.y,
            size: s.size,
            rot: s.rotation,
            tex: (s.texture as usize % atlas.regions.len()) as i32,
        })
        .collect();
    let lights: Vec<LightData> = scene.lights.iter().map(|l| LightData { x: l.x, y: l.y, r: l.radius }).collect();
    let walls: String = scene
        .walls
        .iter()
        .map(|w| {
            let mut c = format!("M {} {}", w.points[0].0, w.points[0].1);
            for &(x, y) in &w.points[1..] {
                c += &format!(" L {x} {y}");
            }
            c
        })
        .collect::<Vec<_>>()
        .join(" ");

    ui.set_textures(ModelRc::new(VecModel::from(textures)));
    // MODE=culled: the model only holds sprites visible in the viewport,
    // refreshed from the spatial grid on every camera change.
    let culled = std::env::var("MODE").as_deref() == Ok("culled");
    // MODE=gl: sprites and lights are drawn by our OpenGL renderer under the
    // Slint scene (rendering notifier); Slint only draws walls and the HUD.
    let gl_mode = std::env::var("MODE").as_deref() == Ok("gl");
    let model = Rc::new(VecModel::from(if culled || gl_mode { Vec::new() } else { sprites.clone() }));
    ui.set_sprites(ModelRc::from(model.clone()));
    ui.set_lights(ModelRc::new(VecModel::from(if gl_mode { Vec::new() } else { lights })));
    ui.set_underlay(gl_mode);
    ui.set_walls(walls.into());
    let visible_count = Rc::new(std::cell::Cell::new(sprites.len()));

    let name = match (culled, gl_mode) {
        (true, _) => "slint (culled model)",
        (_, true) => "slint + OpenGL underlay (custom)",
        _ => "slint (retained, bindings)",
    };
    let camera = Rc::new(std::cell::Cell::new((bench_common::PHASES[0].camera)(0.0)));
    let gl_data = Rc::new((Rc::clone(&scene), atlas));
    let driver = Rc::new(RefCell::new(Driver::new(name)));

    // Frames: measure interval and render CPU time via the rendering notifier.
    let render_start = Rc::new(RefCell::new(Instant::now()));
    {
        let driver = driver.clone();
        let visible_count = visible_count.clone();
        let camera = camera.clone();
        let weak = ui.as_weak();
        let mut gl: Option<(glow::Context, bench_common::gl::GlMap)> = None;
        ui.window()
            .set_rendering_notifier(move |state, api| match state {
                slint::RenderingState::RenderingSetup if gl_mode => {
                    if let slint::GraphicsAPI::NativeOpenGL { get_proc_address } = api {
                        let ctx = unsafe { glow::Context::from_loader_function_cstr(|s| get_proc_address(s)) };
                        let map = unsafe { bench_common::gl::GlMap::new(&ctx, &gl_data.0, &gl_data.1) };
                        gl = Some((ctx, map));
                    } else {
                        panic!("MODE=gl needs an OpenGL renderer: set SLINT_BACKEND=winit-femtovg");
                    }
                }
                slint::RenderingState::BeforeRendering => {
                    *render_start.borrow_mut() = Instant::now();
                    if let (Some((ctx, map)), Some(ui)) = (&gl, weak.upgrade()) {
                        let px = ui.window().size();
                        let scale = ui.window().scale_factor();
                        let vp = (px.width as f32 / scale, px.height as f32 / scale);
                        let uniform = bench_common::gpu::CameraUniform::new(camera.get(), vp);
                        unsafe { map.draw(ctx, uniform, (0, 0, px.width as i32, px.height as i32)) };
                    }
                }
                slint::RenderingState::AfterRendering => {
                    let cpu = render_start.borrow().elapsed().as_secs_f32() * 1000.0;
                    driver.borrow_mut().frame_presented(Some((cpu, visible_count.get())));
                }
                _ => {}
            })
            .expect("rendering notifier needs a GPU renderer (femtovg or skia)");
    }

    // Camera: advance on a fast timer; property changes trigger redraws.
    let timer = Timer::default();
    {
        let weak = ui.as_weak();
        let driver = driver.clone();
        let visible_count = visible_count.clone();
        let camera = camera.clone();
        timer.start(TimerMode::Repeated, Duration::from_millis(1), move || {
            let Some(ui) = weak.upgrade() else { return };
            let mut d = driver.borrow_mut();
            match d.advance() {
                Tick::Draw(cam) => {
                    camera.set(cam);
                    if culled {
                        let size = ui.window().size().to_logical(ui.window().scale_factor());
                        let (x0, y0, x1, y1) = cam.visible((size.width, size.height));
                        let ids = scene.query(x0, y0, x1, y1);
                        visible_count.set(ids.len());
                        model.set_vec(ids.iter().map(|&i| sprites[i as usize].clone()).collect::<Vec<_>>());
                    }
                    ui.set_cam_x(cam.center.0);
                    ui.set_cam_y(cam.center.1);
                    ui.set_zoom(cam.zoom);
                    ui.set_hud(format!("{:.0} fps | zoom {:.1} px/cell", d.fps, cam.zoom).into());
                }
                Tick::Done => {
                    let _ = slint::quit_event_loop();
                }
            }
        });
    }
    ui.run()
}
