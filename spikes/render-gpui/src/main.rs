//! Render spike (ADR-0004): can GPUI's `canvas` primitives draw a battlemap
//! with 20k sprites, walls and lights within budget?
//!
//! Throwaway code. Not part of the hexagonal architecture.
//!
//! Env vars:
//!   SPRITES=20000      number of placed sprites
//!   UNIQUE=200         number of unique synthetic textures
//!   ROT_BUCKETS=24     rotation quantization (1 = no rotation)
//!   WALLS=500 LIGHTS=200
//!   VRAM_MB=512        budget for cached rotated textures (LRU, drop_image)
//!   GEN_BUDGET_MS=4    max CPU time per frame for generating rotated textures
//!   PHASE_SECS=6       duration of each benchmark phase
//!   INTERACTIVE=1      no benchmark: drag to pan, wheel to zoom
//!   PACKS_DIR=<dir>    use UNIQUE real object textures sampled from the
//!                      .dungeondraft_pack files in <dir> (read-only, local only)

mod packs;
mod scene;
mod stats;
mod textures;

use std::{cell::RefCell, rc::Rc, time::Instant};

use gpui::{
    App, Application, Bounds, Context, Corners, MouseButton, MouseDownEvent, MouseMoveEvent,
    PathBuilder, Pixels, Point, Render, ScrollWheelEvent, Window, WindowBounds, WindowOptions,
    canvas, div, hsla, point, prelude::*, px, rgb, size,
};

use scene::{Scene, WORLD};
use stats::Stats;
use textures::TextureCache;

fn env<T: std::str::FromStr>(name: &str, default: T) -> T {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

#[derive(Clone, Copy)]
struct Camera {
    /// World point (grid units) at the viewport center.
    center: (f32, f32),
    /// Screen pixels per grid cell.
    zoom: f32,
}

impl Camera {
    fn to_screen(&self, b: Bounds<Pixels>, x: f32, y: f32) -> Point<Pixels> {
        let cx = f32::from(b.origin.x) + f32::from(b.size.width) / 2.0;
        let cy = f32::from(b.origin.y) + f32::from(b.size.height) / 2.0;
        point(
            px(cx + (x - self.center.0) * self.zoom),
            px(cy + (y - self.center.1) * self.zoom),
        )
    }

    /// Visible world rect (min_x, min_y, max_x, max_y).
    fn visible(&self, b: Bounds<Pixels>) -> (f32, f32, f32, f32) {
        let hw = f32::from(b.size.width) / 2.0 / self.zoom;
        let hh = f32::from(b.size.height) / 2.0 / self.zoom;
        (
            self.center.0 - hw,
            self.center.1 - hh,
            self.center.0 + hw,
            self.center.1 + hh,
        )
    }
}

struct Phase {
    name: &'static str,
    camera: fn(t: f32) -> Camera,
}

const PHASES: &[Phase] = &[
    Phase {
        name: "overview (whole map, all sprites visible)",
        camera: |t| Camera {
            center: (WORLD / 2.0 + (t * 0.8).sin() * 4.0, WORLD / 2.0),
            zoom: 4.5,
        },
    },
    Phase {
        name: "mid zoom pan (32 px/cell)",
        camera: |t| Camera {
            center: (
                WORLD / 2.0 + (t * 0.5).cos() * 60.0,
                WORLD / 2.0 + (t * 0.5).sin() * 60.0,
            ),
            zoom: 32.0,
        },
    },
    Phase {
        name: "close zoom pan (128 px/cell)",
        camera: |t| Camera {
            center: (WORLD / 2.0 + (t * 0.4).cos() * 30.0, WORLD / 2.0 + t * 3.0),
            zoom: 128.0,
        },
    },
    Phase {
        name: "zoom sweep (4.5 -> 160 px/cell)",
        camera: |t| Camera {
            center: (WORLD / 2.0, WORLD / 2.0),
            zoom: 4.5 * (35.0f32).powf(0.5 - 0.5 * (t * 1.1).cos()),
        },
    },
];

struct Shared {
    scene: Scene,
    textures: TextureCache,
    camera: Camera,
    stats: Stats,
    last_visible: usize,
    last_paint_ms: f32,
    /// (cull, sprites, walls, lights) ms of the last paint.
    last_breakdown: [f32; 4],
}

struct Spike {
    shared: Rc<RefCell<Shared>>,
    interactive: bool,
    phase_secs: f32,
    started: Instant,
    last_frame: Option<Instant>,
    drag_from: Option<Point<Pixels>>,
    fps: f32,
}

impl Spike {
    fn new() -> Self {
        let t0 = Instant::now();
        let scene = Scene::generate(
            env("SPRITES", 20_000),
            env("UNIQUE", 200),
            env("WALLS", 500),
            env("LIGHTS", 200),
        );
        let t_scene = t0.elapsed();
        let unique: u32 = env("UNIQUE", 200);
        let sources = match std::env::var("PACKS_DIR") {
            Ok(dir) => packs::sample_textures(dir.as_ref(), unique as usize, textures::LODS[0]),
            Err(_) => (0..unique).map(|t| textures::synth(t, textures::LODS[0])).collect(),
        };
        let textures = TextureCache::new(
            sources,
            env("ROT_BUCKETS", 24),
            env::<usize>("VRAM_MB", 512) * 1024 * 1024,
            env("GEN_BUDGET_MS", 4.0),
        );
        println!(
            "startup: scene {:.0} ms, base textures {:.0} ms ({} unique x 4 LODs)",
            t_scene.as_secs_f32() * 1000.0,
            (t0.elapsed() - t_scene).as_secs_f32() * 1000.0,
            env("UNIQUE", 200)
        );
        Self {
            shared: Rc::new(RefCell::new(Shared {
                scene,
                textures,
                camera: (PHASES[0].camera)(0.0),
                stats: Stats::new(PHASES.iter().map(|p| p.name).collect()),
                last_visible: 0,
                last_paint_ms: 0.0,
                last_breakdown: [0.0; 4],
            })),
            interactive: env("INTERACTIVE", 0) == 1,
            phase_secs: env("PHASE_SECS", 6.0),
            started: Instant::now(),
            last_frame: None,
            drag_from: None,
            fps: 0.0,
        }
    }
}

fn paint_map(b: Bounds<Pixels>, shared: &mut Shared, window: &mut Window) {
    let t0 = Instant::now();
    let Shared {
        scene,
        textures,
        camera,
        ..
    } = shared;
    let cam = *camera;
    let scale = window.scale_factor();
    let (x0, y0, x1, y1) = cam.visible(b);

    window.paint_quad(gpui::fill(b, rgb(0x1e2a1e)));

    // Sprites: culled via uniform grid, drawn in placement order.
    let visible = scene.query(x0, y0, x1, y1);
    let t_cull = t0.elapsed();
    textures.begin_frame();
    // LAYER=1: one paint_layer for all sprites. Skips GPUI's per-primitive
    // BoundsTree ordering, but GPUI then sorts sprites by atlas tile, so
    // overlapping sprites lose their stacking order.
    let mut draw_sprites = |window: &mut Window| {
        for &i in &visible {
            let s = &scene.sprites[i as usize];
            let size_px = s.size * cam.zoom;
            if size_px < 1.0 {
                continue;
            }
            let img = textures.get(s.texture, s.rotation, size_px * scale);
            let p = cam.to_screen(b, s.x - s.size / 2.0, s.y - s.size / 2.0);
            let bounds = Bounds {
                origin: p,
                size: size(px(size_px), px(size_px)),
            };
            let _ = window.paint_image(bounds, Corners::default(), img, 0, false);
        }
    };
    if env("LAYER", 0) == 1 {
        window.paint_layer(b, |window| draw_sprites(window));
    } else {
        draw_sprites(window);
    }
    for evicted in textures.take_evicted() {
        let _ = window.drop_image(evicted);
    }

    let t_sprites = t0.elapsed();
    // Walls: stroked polylines.
    let wall_w = (0.15 * cam.zoom).max(1.0);
    for w in &scene.walls {
        if !w.intersects(x0, y0, x1, y1) {
            continue;
        }
        let mut pb = PathBuilder::stroke(px(wall_w));
        for (k, &(x, y)) in w.points.iter().enumerate() {
            let p = cam.to_screen(b, x, y);
            if k == 0 { pb.move_to(p) } else { pb.line_to(p) }
        }
        if let Ok(path) = pb.build() {
            window.paint_path(path, rgb(0x2b2b2b));
        }
    }

    let t_walls = t0.elapsed();
    // Lights: translucent filled polygons (no additive blending available).
    for l in &scene.lights {
        if l.x + l.radius < x0 || l.x - l.radius > x1 || l.y + l.radius < y0 || l.y - l.radius > y1
        {
            continue;
        }
        let mut pb = PathBuilder::fill();
        for k in 0..32 {
            let a = k as f32 / 32.0 * std::f32::consts::TAU;
            let p = cam.to_screen(b, l.x + a.cos() * l.radius, l.y + a.sin() * l.radius);
            if k == 0 { pb.move_to(p) } else { pb.line_to(p) }
        }
        pb.close();
        if let Ok(path) = pb.build() {
            window.paint_path(path, hsla(l.hue, 0.9, 0.6, 0.18));
        }
    }

    let t_lights = t0.elapsed();
    let ms = |d: std::time::Duration| d.as_secs_f32() * 1000.0;
    shared.last_breakdown = [
        ms(t_cull),
        ms(t_sprites - t_cull),
        ms(t_walls - t_sprites),
        ms(t_lights - t_walls),
    ];
    shared.last_visible = visible.len();
    shared.last_paint_ms = t0.elapsed().as_secs_f32() * 1000.0;
}

impl Render for Spike {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        let interval_ms = self.last_frame.map(|t| (now - t).as_secs_f32() * 1000.0);
        self.last_frame = Some(now);
        if let Some(ms) = interval_ms {
            self.fps = self.fps * 0.9 + (1000.0 / ms.max(0.01)) * 0.1;
        }

        {
            let mut sh = self.shared.borrow_mut();
            if !self.interactive {
                let t = self.started.elapsed().as_secs_f32();
                let phase = (t / self.phase_secs) as usize;
                if phase >= PHASES.len() {
                    sh.stats.report(&sh.textures);
                    cx.quit();
                } else {
                    let local = t - phase as f32 * self.phase_secs;
                    sh.camera = (PHASES[phase].camera)(local);
                    // Skip first second of every phase as warm-up.
                    if let (Some(ms), true) = (interval_ms, local > 1.0) {
                        let (vis, paint, bd) =
                            (sh.last_visible, sh.last_paint_ms, sh.last_breakdown);
                        let (misses, gen_ms) = sh.textures.frame_counters();
                        sh.stats.record(phase, ms, paint, bd, vis, misses, gen_ms);
                    }
                }
            }
        }
        window.request_animation_frame();

        let sh = self.shared.borrow();
        let hud = format!(
            "{:.0} fps | paint {:.1} ms | visible {} | zoom {:.1} px/cell | rotated cache {} imgs / {} MB",
            self.fps,
            sh.last_paint_ms,
            sh.last_visible,
            sh.camera.zoom,
            sh.textures.cached_count(),
            sh.textures.cached_bytes() / (1024 * 1024),
        );
        drop(sh);

        let shared = self.shared.clone();
        div()
            .size_full()
            .relative()
            .child(
                canvas(
                    |_, _, _| {},
                    move |b, _, window, _| paint_map(b, &mut shared.borrow_mut(), window),
                )
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .top_2()
                    .left_2()
                    .px_2()
                    .bg(gpui::black().opacity(0.6))
                    .text_color(gpui::white())
                    .text_sm()
                    .child(hud),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, _, _| this.drag_from = Some(e.position)),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.drag_from = None),
            )
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, _| {
                if let (Some(from), true) = (this.drag_from, this.interactive) {
                    let mut sh = this.shared.borrow_mut();
                    let z = sh.camera.zoom;
                    sh.camera.center.0 -= f32::from(e.position.x - from.x) / z;
                    sh.camera.center.1 -= f32::from(e.position.y - from.y) / z;
                    this.drag_from = Some(e.position);
                }
            }))
            .on_scroll_wheel(cx.listener(|this, e: &ScrollWheelEvent, _, _| {
                if this.interactive {
                    let dy = f32::from(e.delta.pixel_delta(px(20.0)).y);
                    let mut sh = this.shared.borrow_mut();
                    sh.camera.zoom = (sh.camera.zoom * (1.0 + dy * 0.002)).clamp(2.0, 400.0);
                }
            }))
    }
}

fn main() {
    Application::new().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1600.0), px(900.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                focus: true,
                ..Default::default()
            },
            |_, cx| cx.new(|_| Spike::new()),
        )
        .unwrap();
        cx.on_window_closed(|cx| cx.quit()).detach();
        cx.activate(true);
    });
}
