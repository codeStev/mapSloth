//! UI prototype: Slint. Toolbar with tools + search, resizable panes
//! (layers | map viewport | asset browser), virtualized asset list with
//! background-decoded thumbnails, map as OpenGL underlay (our renderer,
//! FemtoVG backend), clipped to the map area.
//!
//! Map: drag to pan, wheel to zoom, click (without dragging) to place the
//! selected asset. AUTO=1 runs the scripted benchmark.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    sync::Arc,
    time::Instant,
};

use proto_common::{
    THUMB_PX,
    assets::AssetIndex,
    glmap::GlMap,
    map::{MapState, TILE},
    metrics::{Recorder, Step},
    thumbs::{DecodeService, Lru},
};
use slint::{Model, ModelNotify, ModelRc, ModelTracker, SharedPixelBuffer};

slint::slint! {
    import { ListView, LineEdit, Button, CheckBox } from "std-widgets.slint";

    export struct Thumb { id: int, image: image, name: string }
    export struct AssetRow { a: Thumb, b: Thumb, c: Thumb }

    component Cell inherits Rectangle {
        in property <Thumb> t;
        in property <int> selected;
        callback select(int);
        visible: t.id >= 0;
        border-radius: 4px;
        background: t.id == selected ? #4a3f8c : touch.has-hover ? #333 : transparent;
        VerticalLayout {
            padding: 4px;
            spacing: 2px;
            Image { source: t.image; height: 96px; image-fit: contain; }
            Text { text: t.name; color: #ddd; font-size: 11px; overflow: elide; horizontal-alignment: center; }
        }
        touch := TouchArea { clicked => { root.select(t.id); } }
    }

    component Splitter inherits Rectangle {
        in-out property <length> size;
        in property <bool> invert;
        width: 5px;
        background: area.has-hover || area.pressed ? #555 : #111;
        area := TouchArea {
            mouse-cursor: col-resize;
            moved => {
                if (self.pressed) {
                    root.size = clamp(root.size + (invert ? -1 : 1) * (self.mouse-x - self.pressed-x), 120px, 700px);
                }
            }
        }
    }

    export component Proto inherits Window {
        title: "MapSloth prototype (Slint)";
        preferred-width: 1600px;
        preferred-height: 900px;
        background: transparent;
        in property <[AssetRow]> rows;
        in property <string> status;
        in-out property <int> selected: -1;
        in-out property <string> query;
        in-out property <length> left-width: 200px;
        in-out property <length> right-width: 340px;
        in-out property <length> grid-scroll <=> list.content-y;
        out property <length> grid-content: list.content-height;
        out property <length> grid-visible: list.visible-height;
        out property <length> map-x: map.x;
        out property <length> map-y: toolbar.height;
        out property <length> map-w: map.width;
        out property <length> map-h: map.height;
        callback search-changed(string);
        callback map-drag(length, length);
        callback map-click(length, length);
        callback map-zoom(length, length, length);

        VerticalLayout {
            toolbar := Rectangle {
                height: 44px;
                background: #2b2b2b;
                HorizontalLayout {
                    padding: 6px;
                    spacing: 4px;
                    for tool in ["Select", "Place", "Wall", "Door", "Light"]: Button { text: tool; checkable: true; }
                    Rectangle { horizontal-stretch: 1; }
                    LineEdit {
                        width: 300px;
                        placeholder-text: "Search assets";
                        text <=> root.query;
                        edited(t) => { root.search-changed(t); }
                    }
                    Rectangle { horizontal-stretch: 1; }
                    Text { text: root.status; color: #ddd; vertical-alignment: center; }
                }
            }
            HorizontalLayout {
                Rectangle {
                    width: root.left-width;
                    background: #242424;
                    VerticalLayout {
                        padding: 6px;
                        alignment: start;
                        Text { text: "Layers"; color: white; font-weight: 700; horizontal-alignment: center; }
                        for layer in ["GM notes", "Lights", "Walls & doors", "Objects", "Terrain", "Floor"]: CheckBox { text: layer; checked: true; }
                    }
                }
                Splitter { size <=> root.left-width; }
                map := Rectangle {
                    horizontal-stretch: 1;
                    property <length> down-x;
                    property <length> down-y;
                    property <bool> dragged;
                    TouchArea {
                        pointer-event(e) => {
                            if (e.kind == PointerEventKind.down) {
                                parent.down-x = self.mouse-x;
                                parent.down-y = self.mouse-y;
                                parent.dragged = false;
                            } else if (e.kind == PointerEventKind.up && !parent.dragged) {
                                root.map-click(self.mouse-x, self.mouse-y);
                            }
                        }
                        moved => {
                            if (self.pressed) {
                                parent.dragged = parent.dragged || abs(self.mouse-x - parent.down-x) > 3px || abs(self.mouse-y - parent.down-y) > 3px;
                                root.map-drag(self.mouse-x - parent.down-x, self.mouse-y - parent.down-y);
                                parent.down-x = self.mouse-x;
                                parent.down-y = self.mouse-y;
                            }
                        }
                        scroll-event(e) => {
                            root.map-zoom(self.mouse-x, self.mouse-y, e.delta-y);
                            accept
                        }
                    }
                }
                Splitter { size <=> root.right-width; invert: true; }
                Rectangle {
                    width: root.right-width;
                    background: #242424;
                    VerticalLayout {
                        padding-top: 6px;
                        Text { text: "Assets"; color: white; font-weight: 700; horizontal-alignment: center; }
                        list := ListView {
                            for row in root.rows: HorizontalLayout {
                                height: 124px;
                                Cell { t: row.a; selected: root.selected; select(id) => { root.selected = id; } }
                                Cell { t: row.b; selected: root.selected; select(id) => { root.selected = id; } }
                                Cell { t: row.c; selected: root.selected; select(id) => { root.selected = id; } }
                            }
                        }
                    }
                }
            }
        }
    }
}

const COLUMNS: usize = 3;

/// Lazy, virtualized model: Slint asks only for visible rows, which
/// requests their thumbnails; rows are refreshed when thumbnails arrive.
struct AssetRows {
    index: Arc<AssetIndex>,
    decoder: Rc<DecodeService>,
    thumbs: RefCell<Lru<u32, slint::Image>>,
    ids: RefCell<Vec<u32>>,
    /// Asset id → row, for rows Slint asked for (to notify on arrival).
    shown: RefCell<HashMap<u32, usize>>,
    notify: ModelNotify,
}

impl AssetRows {
    fn thumb(&self, slot: usize) -> Thumb {
        let Some(&id) = self.ids.borrow().get(slot) else {
            return Thumb { id: -1, image: Default::default(), name: Default::default() };
        };
        let image = match self.thumbs.borrow_mut().get(&id) {
            Some(img) => img.clone(),
            None => {
                self.decoder.request(id, THUMB_PX);
                self.shown.borrow_mut().insert(id, slot / COLUMNS);
                Default::default()
            }
        };
        Thumb { id: id as i32, image, name: self.index.entries[id as usize].name.as_str().into() }
    }

    fn set_ids(&self, ids: Vec<u32>) {
        *self.ids.borrow_mut() = ids;
        self.shown.borrow_mut().clear();
        self.notify.reset();
    }

    fn thumbnail_arrived(&self, id: u32, image: slint::Image) {
        self.thumbs.borrow_mut().insert(id, image);
        // End the borrow before notifying: Slint calls row_data() synchronously.
        let row = self.shown.borrow_mut().remove(&id);
        if let Some(row) = row {
            self.notify.row_changed(row);
        }
    }
}

impl Model for AssetRows {
    type Data = AssetRow;

    fn row_count(&self) -> usize {
        self.ids.borrow().len().div_ceil(COLUMNS)
    }

    fn row_data(&self, row: usize) -> Option<AssetRow> {
        (row < self.row_count()).then(|| AssetRow {
            a: self.thumb(row * COLUMNS),
            b: self.thumb(row * COLUMNS + 1),
            c: self.thumb(row * COLUMNS + 2),
        })
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
}

fn image(img: &bench_common::image::RgbaImage) -> slint::Image {
    slint::Image::from_rgba8(SharedPixelBuffer::clone_from_slice(img.as_raw(), img.width(), img.height()))
}

fn main() -> Result<(), slint::PlatformError> {
    let process_start = Instant::now();
    // The map underlay needs an OpenGL renderer.
    if std::env::var_os("SLINT_BACKEND").is_none() {
        // SAFETY: single-threaded at this point.
        unsafe { std::env::set_var("SLINT_BACKEND", "winit-femtovg") };
    }
    let index = Arc::new(AssetIndex::from_env());
    let scene = Rc::new(bench_common::standard_scene());
    let decoder = Rc::new(DecodeService::new(index.clone()));
    let map = Rc::new(RefCell::new(MapState::new(&scene)));
    let recorder = Rc::new(RefCell::new(Recorder::new("Slint", process_start)));

    let ui = Proto::new()?;
    let rows = Rc::new(AssetRows {
        index: index.clone(),
        decoder: decoder.clone(),
        thumbs: RefCell::new(Lru::new(3000)),
        ids: RefCell::new((0..index.entries.len() as u32).collect()),
        shown: RefCell::default(),
        notify: ModelNotify::default(),
    });
    ui.set_rows(ModelRc::from(rows.clone()));

    {
        let rows = rows.clone();
        let index = index.clone();
        ui.on_search_changed(move |q| rows.set_ids(index.search(&q)));
    }
    {
        let map = map.clone();
        ui.on_map_drag(move |dx, dy| map.borrow_mut().pan_px(dx, dy));
    }
    {
        let (map, weak, decoder) = (map.clone(), ui.as_weak(), decoder.clone());
        ui.on_map_click(move |x, y| {
            let Some(ui) = weak.upgrade() else { return };
            if ui.get_selected() < 0 {
                return;
            }
            let mut map = map.borrow_mut();
            let world = map.screen_to_world((x, y), (ui.get_map_w(), ui.get_map_h()));
            if let Some(asset) = map.place(ui.get_selected() as u32, world, 2.0) {
                decoder.request(asset, TILE);
            }
        });
    }
    {
        let (map, weak) = (map.clone(), ui.as_weak());
        ui.on_map_zoom(move |x, y, delta| {
            let Some(ui) = weak.upgrade() else { return };
            let factor = (1.0 + delta * 0.002).clamp(0.5, 2.0);
            map.borrow_mut().zoom_at((x, y), (ui.get_map_w(), ui.get_map_h()), factor);
        });
    }

    let gl: Rc<RefCell<Option<(glow::Context, GlMap)>>> = Rc::default();
    let last_frame = Cell::new(Instant::now());
    let weak = ui.as_weak();
    ui.window()
        .set_rendering_notifier(move |state, api| {
            let Some(ui) = weak.upgrade() else { return };
            match state {
                slint::RenderingState::RenderingSetup => {
                    let slint::GraphicsAPI::NativeOpenGL { get_proc_address } = api else {
                        panic!("needs an OpenGL renderer: SLINT_BACKEND=winit-femtovg");
                    };
                    let ctx = unsafe { glow::Context::from_loader_function_cstr(|s| get_proc_address(s)) };
                    let glmap = unsafe { GlMap::new(&ctx, &scene) };
                    gl.replace(Some((ctx, glmap)));
                }
                slint::RenderingState::BeforeRendering => {
                    if let Some((ctx, glmap)) = gl.borrow_mut().as_mut() {
                        let s = ui.window().scale_factor();
                        let win_h = ui.window().size().height as f32;
                        let (x, y, w, h) = (ui.get_map_x(), ui.get_map_y(), ui.get_map_w(), ui.get_map_h());
                        let rect = ((x * s) as i32, (win_h - (y + h) * s) as i32, (w * s) as i32, (h * s) as i32);
                        let mut map = map.borrow_mut();
                        unsafe {
                            glmap.sync(ctx, &mut map, 16);
                            glmap.draw(ctx, &map, rect, (w, h));
                        }
                    }
                }
                slint::RenderingState::AfterRendering => {
                    let now = Instant::now();
                    let dt = (now - last_frame.replace(now)).as_secs_f32();
                    for d in decoder.poll() {
                        if d.px == TILE {
                            map.borrow_mut().texture_loaded(d.id, d.image);
                        } else {
                            recorder.borrow_mut().thumb_latency(d.latency_ms);
                            rows.thumbnail_arrived(d.id, image(&d.image));
                        }
                    }
                    let step = recorder.borrow_mut().frame();
                    match step {
                        Step::Run { action, entered, .. } => {
                            if let (true, Some(q)) = (entered, action.search) {
                                ui.set_query(q.into());
                                rows.set_ids(rows.index.search(q));
                            }
                            if action.grid_scroll > 0.0 {
                                let max = (ui.get_grid_content() - ui.get_grid_visible()).max(0.0);
                                let next = ui.get_grid_scroll() - action.grid_scroll * dt;
                                ui.set_grid_scroll(if -next >= max { 0.0 } else { next });
                            }
                            if action.pan_map {
                                map.borrow_mut().pan_px(-400.0 * dt, -150.0 * dt);
                            }
                        }
                        Step::Done => {
                            let _ = slint::quit_event_loop();
                            return;
                        }
                        Step::Manual => {}
                    }
                    let fps = recorder.borrow().fps;
                    ui.set_status(format!("{fps:.0} fps | {} thumbs cached", rows.thumbs.borrow().len()).into());
                    ui.window().request_redraw();
                }
                _ => {}
            }
        })
        .expect("rendering notifier needs a GPU renderer");
    ui.run()
}
