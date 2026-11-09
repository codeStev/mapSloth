//! Render benchmark: GTK 4 (gtk4-rs 0.11, GSK GPU renderer).
//!
//! MODE=native  custom widget snapshot: one texture node per visible sprite
//!              (save/translate/rotate/restore), walls as one stroked path,
//!              lights as translucent filled circles
//! MODE=gl      GLArea with the shared instanced OpenGL renderer

use std::{cell::RefCell, rc::Rc, time::Instant};

use bench_common::{Atlas, Driver, Scene, Tick, gl::GlMap, gpu::CameraUniform};
use gtk::{gdk, glib, graphene, gsk, prelude::*, subclass::prelude::*};

type Painter = Box<dyn Fn(&gtk::Snapshot, f32, f32)>;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct MapView {
        pub painter: RefCell<Option<Painter>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for MapView {
        const NAME: &'static str = "MapSlothBenchView";
        type Type = super::MapView;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for MapView {}

    impl WidgetImpl for MapView {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let w = self.obj();
            if let Some(paint) = &*self.painter.borrow() {
                paint(snapshot, w.width() as f32, w.height() as f32);
            }
        }
    }
}

glib::wrapper! {
    pub struct MapView(ObjectSubclass<imp::MapView>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

fn rgba(r: u8, g: u8, b: u8, a: f32) -> gdk::RGBA {
    gdk::RGBA::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a)
}

/// One GDK texture per unique texture (GDK has no sub-texture regions).
fn textures(atlas: &Atlas) -> Vec<gdk::Texture> {
    atlas
        .regions
        .iter()
        .map(|r| {
            let [x, y, w, h] = r.px;
            let tile = bench_common::image::imageops::crop_imm(&atlas.pages[r.page as usize], x, y, w, h).to_image();
            let bytes = glib::Bytes::from_owned(tile.into_raw());
            gdk::MemoryTexture::new(w as i32, h as i32, gdk::MemoryFormat::R8g8b8a8, &bytes, (w * 4) as usize).upcast()
        })
        .collect()
}

fn native_view(app: &gtk::Application, scene: Rc<Scene>, atlas: Atlas, driver: Rc<RefCell<Driver>>) -> gtk::Widget {
    let view: MapView = glib::Object::new();
    let textures = textures(&atlas);
    let app = app.clone();
    let painter: Painter = Box::new(move |snap, w, h| {
        let mut d = driver.borrow_mut();
        let cam = match d.tick() {
            Tick::Draw(cam) => cam,
            Tick::Done => {
                app.quit();
                return;
            }
        };
        let t0 = Instant::now();
        let vp = (w, h);
        let (x0, y0, x1, y1) = cam.visible(vp);
        snap.append_color(&rgba(0x1e, 0x2a, 0x1e, 1.0), &graphene::Rect::new(0.0, 0.0, w, h));

        let ids = scene.query(x0, y0, x1, y1);
        for &i in &ids {
            let s = &scene.sprites[i as usize];
            let size = s.size * cam.zoom;
            if size < 1.0 {
                continue;
            }
            let (sx, sy) = cam.to_screen(vp, s.x, s.y);
            snap.save();
            snap.translate(&graphene::Point::new(sx, sy));
            snap.rotate(s.rotation);
            snap.append_scaled_texture(
                &textures[s.texture as usize % textures.len()],
                if bench_common::env("TRILINEAR", 1) == 1 { gsk::ScalingFilter::Trilinear } else { gsk::ScalingFilter::Linear },
                &graphene::Rect::new(-size / 2.0, -size / 2.0, size, size),
            );
            snap.restore();
        }

        let walls = gsk::PathBuilder::new();
        for wall in scene.walls.iter().filter(|wl| wl.intersects(x0, y0, x1, y1)) {
            let (px, py) = cam.to_screen(vp, wall.points[0].0, wall.points[0].1);
            walls.move_to(px, py);
            for &(x, y) in &wall.points[1..] {
                let (px, py) = cam.to_screen(vp, x, y);
                walls.line_to(px, py);
            }
        }
        snap.append_stroke(&walls.to_path(), &gsk::Stroke::new((0.15 * cam.zoom).max(1.0)), &rgba(43, 43, 43, 1.0));

        for l in &scene.lights {
            if l.x + l.radius < x0 || l.x - l.radius > x1 || l.y + l.radius < y0 || l.y - l.radius > y1 {
                continue;
            }
            let (cx, cy) = cam.to_screen(vp, l.x, l.y);
            let circle = gsk::PathBuilder::new();
            circle.add_circle(&graphene::Point::new(cx, cy), l.radius * cam.zoom);
            snap.append_fill(&circle.to_path(), gsk::FillRule::Winding, &rgba(255, 190, 90, 0.18));
        }
        d.record_cpu(t0.elapsed().as_secs_f32() * 1000.0, ids.len());
    });
    view.imp().painter.replace(Some(painter));
    view.add_tick_callback(|w, _| {
        w.queue_draw();
        glib::ControlFlow::Continue
    });
    view.upcast()
}

/// GL function loader via EGL (GTK 4 uses EGL on Wayland and X11).
fn egl_loader() -> impl Fn(&str) -> *const std::ffi::c_void {
    let lib = unsafe { libloading::Library::new("libEGL.so.1") }.expect("libEGL.so.1");
    let get: libloading::Symbol<unsafe extern "C" fn(*const std::ffi::c_char) -> *const std::ffi::c_void> =
        unsafe { lib.get(b"eglGetProcAddress\0") }.expect("eglGetProcAddress");
    let get = *get;
    std::mem::forget(lib);
    move |name| {
        let c = std::ffi::CString::new(name).unwrap();
        unsafe { get(c.as_ptr()) }
    }
}

fn gl_view(app: &gtk::Application, scene: Rc<Scene>, atlas: Atlas, driver: Rc<RefCell<Driver>>) -> gtk::Widget {
    let area = gtk::GLArea::new();
    let state: Rc<RefCell<Option<(glow::Context, GlMap)>>> = Rc::default();
    {
        let state = state.clone();
        area.connect_realize(move |area| {
            area.make_current();
            if let Some(e) = area.error() {
                panic!("GLArea: {e}");
            }
            let gl = unsafe { glow::Context::from_loader_function(egl_loader()) };
            let map = unsafe { GlMap::new(&gl, &scene, &atlas) };
            state.replace(Some((gl, map)));
        });
    }
    let app = app.clone();
    area.connect_render(move |area, _| {
        let mut d = driver.borrow_mut();
        let cam = match d.tick() {
            Tick::Draw(cam) => cam,
            Tick::Done => {
                app.quit();
                return glib::Propagation::Stop;
            }
        };
        let t0 = Instant::now();
        let scale = area.scale_factor();
        let (w, h) = (area.width(), area.height());
        if let Some((gl, map)) = &*state.borrow() {
            let uniform = CameraUniform::new(cam, (w as f32, h as f32));
            unsafe { map.draw(gl, uniform, (0, 0, w * scale, h * scale)) };
        }
        d.record_cpu(t0.elapsed().as_secs_f32() * 1000.0, 0);
        glib::Propagation::Stop
    });
    area.add_tick_callback(|a, _| {
        a.queue_render();
        glib::ControlFlow::Continue
    });
    area.upcast()
}

fn main() -> glib::ExitCode {
    let app = gtk::Application::builder().application_id("dev.mapsloth.bench.gtk").build();
    app.connect_activate(|app| {
        let gl = std::env::var("MODE").as_deref() == Ok("gl");
        let scene = Rc::new(bench_common::standard_scene());
        let atlas = Atlas::from_env();
        let name = if gl { "gtk4 GLArea (custom OpenGL)" } else { "gtk4 snapshot (native GSK)" };
        let driver = Rc::new(RefCell::new(Driver::new(name)));
        let view = if gl { gl_view(app, scene, atlas, driver) } else { native_view(app, scene, atlas, driver) };
        gtk::ApplicationWindow::builder()
            .application(app)
            .title("render-gtk")
            .default_width(1600)
            .default_height(900)
            .child(&view)
            .build()
            .present();
    });
    app.run_with_args::<&str>(&[])
}
