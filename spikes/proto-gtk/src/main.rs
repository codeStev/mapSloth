//! UI prototype: GTK4. Header bar with tools + search, resizable panes
//! (layers | map viewport | asset browser), virtualized asset grid with
//! background-decoded thumbnails, map in a GLArea (our OpenGL renderer).
//!
//! Map: drag with middle/right button to pan, wheel to zoom, left click to
//! place the selected asset. AUTO=1 runs the scripted benchmark.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    sync::Arc,
    time::Instant,
};

use gtk::{gdk, gio, glib, prelude::*};
use proto_common::{
    THUMB_PX,
    assets::AssetIndex,
    glmap::GlMap,
    map::{MapState, TILE},
    metrics::{Recorder, Step},
    thumbs::{DecodeService, Lru},
};

struct App {
    index: Arc<AssetIndex>,
    decoder: DecodeService,
    thumbs: RefCell<Lru<u32, gdk::Texture>>,
    /// Pictures currently bound to an asset id (visible grid cells).
    bound: RefCell<HashMap<u32, Vec<glib::WeakRef<gtk::Picture>>>>,
    map: RefCell<MapState>,
    selected: Cell<Option<u32>>,
    recorder: RefCell<Recorder>,
}

fn texture(img: &bench_common::image::RgbaImage) -> gdk::Texture {
    let (w, h) = img.dimensions();
    let bytes = glib::Bytes::from(img.as_raw().as_slice());
    gdk::MemoryTexture::new(w as i32, h as i32, gdk::MemoryFormat::R8g8b8a8, &bytes, (w * 4) as usize).upcast()
}

/// GL function loader via libepoxy, which GTK ships on every platform
/// (EGL/GLX on Linux, WGL on Windows). Epoxy exports each GL function as a
/// data symbol `epoxy_glXxx` holding a dispatch function pointer.
fn gl_loader() -> impl Fn(&str) -> *const std::ffi::c_void {
    #[cfg(windows)]
    const EPOXY: &str = "libepoxy-0.dll";
    #[cfg(target_os = "macos")]
    const EPOXY: &str = "libepoxy.0.dylib";
    #[cfg(all(unix, not(target_os = "macos")))]
    const EPOXY: &str = "libepoxy.so.0";
    let lib = unsafe { libloading::Library::new(EPOXY) }.expect("libepoxy (shipped with GTK)");
    move |name| {
        let symbol = format!("epoxy_{name}\0");
        match unsafe { lib.get::<*const *const std::ffi::c_void>(symbol.as_bytes()) } {
            Ok(var) => unsafe { **var },
            Err(_) => std::ptr::null(),
        }
    }
}

fn asset_store(ids: impl IntoIterator<Item = u32>) -> Vec<glib::BoxedAnyObject> {
    ids.into_iter().map(glib::BoxedAnyObject::new).collect()
}

fn asset_browser(app: &Rc<App>) -> (gtk::Widget, gio::ListStore, gtk::ScrolledWindow) {
    let store = gio::ListStore::new::<glib::BoxedAnyObject>();
    store.extend_from_slice(&asset_store(0..app.index.entries.len() as u32));

    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().unwrap();
        let picture = gtk::Picture::new();
        picture.set_size_request(THUMB_PX as i32, THUMB_PX as i32);
        picture.set_content_fit(gtk::ContentFit::Contain);
        let label = gtk::Label::new(None);
        label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        label.set_max_width_chars(12);
        label.add_css_class("caption");
        let cell = gtk::Box::new(gtk::Orientation::Vertical, 2);
        cell.append(&picture);
        cell.append(&label);
        item.set_child(Some(&cell));
    });
    {
        let app = app.clone();
        factory.connect_bind(move |_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().unwrap();
            let id = *item.item().unwrap().downcast::<glib::BoxedAnyObject>().unwrap().borrow::<u32>();
            let cell = item.child().unwrap();
            let picture = cell.first_child().unwrap().downcast::<gtk::Picture>().unwrap();
            let label = picture.next_sibling().unwrap().downcast::<gtk::Label>().unwrap();
            label.set_text(&app.index.entries[id as usize].name);
            match app.thumbs.borrow_mut().get(&id) {
                Some(tex) => picture.set_paintable(Some(tex)),
                None => {
                    picture.set_paintable(None::<&gdk::Paintable>);
                    app.decoder.request(id, THUMB_PX);
                }
            }
            app.bound.borrow_mut().entry(id).or_default().push(picture.downgrade());
        });
    }
    {
        let app = app.clone();
        factory.connect_unbind(move |_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().unwrap();
            if let (Some(obj), Some(cell)) = (item.item(), item.child()) {
                let id = *obj.downcast::<glib::BoxedAnyObject>().unwrap().borrow::<u32>();
                let picture = cell.first_child().unwrap();
                if let Some(v) = app.bound.borrow_mut().get_mut(&id) {
                    v.retain(|w| w.upgrade().is_some_and(|p| p.upcast_ref::<gtk::Widget>() != &picture));
                }
            }
        });
    }

    let selection = gtk::SingleSelection::new(Some(store.clone()));
    {
        let app = app.clone();
        selection.connect_selected_item_notify(move |sel| {
            let id = sel.selected_item().map(|o| *o.downcast::<glib::BoxedAnyObject>().unwrap().borrow::<u32>());
            app.selected.set(id);
        });
    }
    let grid = gtk::GridView::new(Some(selection), Some(factory));
    grid.set_max_columns(8);
    grid.set_min_columns(2);
    let scroller = gtk::ScrolledWindow::builder().child(&grid).vexpand(true).build();
    let title = gtk::Label::new(Some("Assets"));
    title.add_css_class("heading");
    let panel = gtk::Box::new(gtk::Orientation::Vertical, 6);
    panel.set_margin_top(6);
    panel.append(&title);
    panel.append(&scroller);
    panel.set_size_request(320, -1);
    (panel.upcast(), store, scroller)
}

fn layers_panel() -> gtk::Widget {
    let list = gtk::ListBox::new();
    for name in ["GM notes", "Lights", "Walls & doors", "Objects", "Terrain", "Floor"] {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        row.append(&gtk::CheckButton::builder().active(true).build());
        row.append(&gtk::Label::new(Some(name)));
        list.append(&row);
    }
    let title = gtk::Label::new(Some("Layers"));
    title.add_css_class("heading");
    let panel = gtk::Box::new(gtk::Orientation::Vertical, 6);
    panel.set_margin_top(6);
    panel.append(&title);
    panel.append(&list);
    panel.set_size_request(200, -1);
    panel.upcast()
}

fn map_view(app: &Rc<App>, scene: Rc<bench_common::Scene>) -> gtk::GLArea {
    let area = gtk::GLArea::new();
    area.set_hexpand(true);
    let gl: Rc<RefCell<Option<(glow::Context, GlMap)>>> = Rc::default();
    {
        let gl = gl.clone();
        area.connect_realize(move |area| {
            area.make_current();
            if let Some(e) = area.error() {
                panic!("GLArea: {e}");
            }
            let ctx = unsafe { glow::Context::from_loader_function(gl_loader()) };
            let map = unsafe { GlMap::new(&ctx, &scene) };
            gl.replace(Some((ctx, map)));
        });
    }
    {
        let app = app.clone();
        area.connect_render(move |area, _| {
            let mut gl = gl.borrow_mut();
            if let Some((ctx, glmap)) = gl.as_mut() {
                let mut map = app.map.borrow_mut();
                let s = area.scale_factor();
                let (w, h) = (area.width(), area.height());
                unsafe {
                    glmap.sync(ctx, &mut map, 16);
                    glmap.draw(ctx, &map, (0, 0, w * s, h * s), (w as f32, h as f32));
                }
            }
            glib::Propagation::Stop
        });
    }

    // Pan: drag with middle or right button.
    let drag = gtk::GestureDrag::new();
    drag.set_button(0);
    let last = Rc::new(Cell::new((0.0, 0.0)));
    {
        let last = last.clone();
        drag.connect_drag_begin(move |_, _, _| last.set((0.0, 0.0)));
    }
    {
        let app = app.clone();
        drag.connect_drag_update(move |g, dx, dy| {
            if g.current_button() == gdk::BUTTON_PRIMARY {
                return;
            }
            let (lx, ly) = last.replace((dx, dy));
            app.map.borrow_mut().pan_px((dx - lx) as f32, (dy - ly) as f32);
        });
    }
    area.add_controller(drag);

    // Place: left click.
    let click = gtk::GestureClick::new();
    {
        let app = app.clone();
        let area_ref = area.downgrade();
        click.connect_released(move |_, _, x, y| {
            let (Some(area), Some(asset)) = (area_ref.upgrade(), app.selected.get()) else { return };
            let vp = (area.width() as f32, area.height() as f32);
            let mut map = app.map.borrow_mut();
            let world = map.screen_to_world((x as f32, y as f32), vp);
            if let Some(asset) = map.place(asset, world, 2.0) {
                app.decoder.request(asset, TILE);
            }
        });
    }
    area.add_controller(click);

    // Zoom: wheel around the cursor.
    let cursor = Rc::new(Cell::new((0.0f32, 0.0f32)));
    let motion = gtk::EventControllerMotion::new();
    {
        let cursor = cursor.clone();
        motion.connect_motion(move |_, x, y| cursor.set((x as f32, y as f32)));
    }
    area.add_controller(motion);
    let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
    {
        let app = app.clone();
        let area_ref = area.downgrade();
        scroll.connect_scroll(move |_, _, dy| {
            if let Some(area) = area_ref.upgrade() {
                let vp = (area.width() as f32, area.height() as f32);
                app.map.borrow_mut().zoom_at(cursor.get(), vp, (1.0 - dy as f32 * 0.1).max(0.1));
            }
            glib::Propagation::Stop
        });
    }
    area.add_controller(scroll);
    area
}

fn build(gtk_app: &gtk::Application, process_start: Instant) {
    let index = Arc::new(AssetIndex::from_env());
    let scene = Rc::new(bench_common::standard_scene());
    let app = Rc::new(App {
        decoder: DecodeService::new(index.clone()),
        index,
        thumbs: RefCell::new(Lru::new(3000)),
        bound: RefCell::default(),
        map: RefCell::new(MapState::new(&scene)),
        selected: Cell::new(None),
        recorder: RefCell::new(Recorder::new("GTK4", process_start)),
    });

    let (browser, store, scroller) = asset_browser(&app);
    let map = map_view(&app, scene);

    let inner = gtk::Paned::builder()
        .orientation(gtk::Orientation::Horizontal)
        .start_child(&layers_panel())
        .end_child(&map)
        .shrink_start_child(false)
        .build();
    let outer = gtk::Paned::builder()
        .orientation(gtk::Orientation::Horizontal)
        .start_child(&inner)
        .end_child(&browser)
        .shrink_end_child(false)
        .resize_end_child(false)
        .build();

    let header = gtk::HeaderBar::new();
    let tools = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    tools.add_css_class("linked");
    let mut first: Option<gtk::ToggleButton> = None;
    for name in ["Select", "Place", "Wall", "Door", "Light"] {
        let b = gtk::ToggleButton::with_label(name);
        match &first {
            Some(f) => b.set_group(Some(f)),
            None => {
                b.set_active(true);
                first = Some(b.clone());
            }
        }
        tools.append(&b);
    }
    header.pack_start(&tools);
    let search = gtk::SearchEntry::builder().placeholder_text("Search assets").width_chars(30).build();
    header.set_title_widget(Some(&search));
    let status = gtk::Label::new(None);
    header.pack_end(&status);
    {
        let app = app.clone();
        let store = store.clone();
        search.connect_search_changed(move |e| {
            let ids = app.index.search(&e.text());
            store.splice(0, store.n_items(), &asset_store(ids));
        });
    }

    let window = gtk::ApplicationWindow::builder()
        .application(gtk_app)
        .title("MapSloth prototype (GTK4)")
        .default_width(1600)
        .default_height(900)
        .titlebar(&header)
        .child(&outer)
        .build();
    outer.set_position(1600 - 340);
    inner.set_position(200);

    // Per frame: deliver decoded images, drive the scripted benchmark, redraw the map.
    let last_tick = Cell::new(Instant::now());
    let gtk_app = gtk_app.clone();
    window.add_tick_callback(move |_, _| {
        let now = Instant::now();
        let dt = (now - last_tick.replace(now)).as_secs_f32();
        for d in app.decoder.poll() {
            if d.px == TILE {
                app.map.borrow_mut().texture_loaded(d.id, d.image);
                continue;
            }
            app.recorder.borrow_mut().thumb_latency(d.latency_ms);
            let tex = texture(&d.image);
            if let Some(pics) = app.bound.borrow_mut().remove(&d.id) {
                for p in pics.iter().filter_map(|w| w.upgrade()) {
                    p.set_paintable(Some(&tex));
                }
            }
            app.thumbs.borrow_mut().insert(d.id, tex);
        }

        let step = app.recorder.borrow_mut().frame();
        match step {
            Step::Run { action, entered, .. } => {
                if let (true, Some(q)) = (entered, action.search) {
                    search.set_text(q);
                }
                if action.grid_scroll > 0.0 {
                    let adj = scroller.vadjustment();
                    let next = adj.value() + (action.grid_scroll * dt) as f64;
                    adj.set_value(if next >= adj.upper() - adj.page_size() { 0.0 } else { next });
                }
                if action.pan_map {
                    app.map.borrow_mut().pan_px(-400.0 * dt, -150.0 * dt);
                }
            }
            Step::Done => {
                gtk_app.quit();
                return glib::ControlFlow::Break;
            }
            Step::Manual => {}
        }
        let r = app.recorder.borrow();
        status.set_text(&format!("{:.0} fps | {} thumbs cached", r.fps, app.thumbs.borrow().len()));
        map.queue_render();
        glib::ControlFlow::Continue
    });
    window.present();
}

fn main() -> glib::ExitCode {
    let start = Instant::now();
    let app = gtk::Application::builder().application_id("dev.mapsloth.proto.gtk").build();
    app.connect_activate(move |a| build(a, start));
    app.run_with_args::<&str>(&[])
}
