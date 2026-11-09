//! Render benchmark: iced 0.14 (wgpu backend).
//!
//! MODE=native  canvas with rotated images (one image handle per texture),
//!              walls as strokes, lights as translucent polygons
//! MODE=custom  shader widget: GPU-resident instances, one draw call,
//!              additive lights; walls in a canvas on top

mod gpu_renderer;

use std::{cell::Cell, sync::OnceLock, time::Instant};

use bench_common::{
    Atlas, Camera, Driver, Scene, Tick, gpu::CameraUniform, light_polygon,
};
use iced::{
    Color, Element, Length, Point, Radians, Rectangle, Renderer, Size, Subscription, Task, Theme,
    mouse, wgpu,
    widget::{
        canvas::{self, Frame, Geometry, Path, Stroke},
        image, shader, stack,
    },
};
use gpu_renderer::MapGpu;

/// Scene and atlas for the custom pipeline: `Pipeline::new` only gets the device.
static SHARED: OnceLock<(Scene, Atlas)> = OnceLock::new();

#[derive(Debug, Clone)]
enum Message {
    Frame,
}

struct App {
    custom: bool,
    driver: Driver,
    camera: Camera,
    handles: Vec<image::Handle>,
    /// CPU time of the last canvas draw, recorded on the next tick.
    last_cpu: Cell<(f32, usize)>,
}

impl App {
    fn new() -> Self {
        let custom = std::env::var("MODE").as_deref() == Ok("custom");
        let (_, atlas) = SHARED.get_or_init(|| (bench_common::standard_scene(), Atlas::from_env()));
        // Canvas images have no source rect, so cut one handle per texture.
        let handles = if custom {
            Vec::new()
        } else {
            atlas
                .regions
                .iter()
                .map(|r| {
                    let [x, y, w, h] = r.px;
                    let tile = bench_common::image::imageops::crop_imm(&atlas.pages[r.page as usize], x, y, w, h).to_image();
                    image::Handle::from_rgba(w, h, tile.into_raw())
                })
                .collect()
        };
        let name = if custom { "iced + shader widget (custom wgpu)" } else { "iced canvas (native)" };
        Self {
            custom,
            driver: Driver::new(name),
            camera: (bench_common::PHASES[0].camera)(0.0),
            handles,
            last_cpu: Cell::new((0.0, 0)),
        }
    }

    fn update(&mut self, _: Message) -> Task<Message> {
        let (cpu, visible) = self.last_cpu.get();
        self.driver.record_cpu(cpu, visible);
        match self.driver.tick() {
            Tick::Draw(cam) => {
                self.camera = cam;
                Task::none()
            }
            Tick::Done => iced::exit(),
        }
    }

    fn view(&self) -> Element<'_, Message> {
        let map = canvas::Canvas::new(MapCanvas { app: self }).width(Length::Fill).height(Length::Fill);
        if self.custom {
            stack![
                shader(MapShader { camera: self.camera }).width(Length::Fill).height(Length::Fill),
                map
            ]
            .into()
        } else {
            map.into()
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        iced::window::frames().map(|_| Message::Frame)
    }
}

struct MapCanvas<'a> {
    app: &'a App,
}

impl canvas::Program<Message> for MapCanvas<'_> {
    type State = ();

    fn draw(&self, _: &(), renderer: &Renderer, _: &Theme, bounds: Rectangle, _: mouse::Cursor) -> Vec<Geometry> {
        let t0 = Instant::now();
        let (scene, _) = SHARED.get().unwrap();
        let cam = self.app.camera;
        let vp = (bounds.width, bounds.height);
        let (x0, y0, x1, y1) = cam.visible(vp);
        let to_point = |x: f32, y: f32| {
            let (sx, sy) = cam.to_screen(vp, x, y);
            Point::new(sx, sy)
        };
        let mut frame = Frame::new(renderer, bounds.size());
        let mut visible = scene.sprites.len();

        if !self.app.custom {
            frame.fill_rectangle(Point::ORIGIN, bounds.size(), Color::from_rgb8(0x1e, 0x2a, 0x1e));
            let ids = scene.query(x0, y0, x1, y1);
            visible = ids.len();
            for &i in &ids {
                let s = &scene.sprites[i as usize];
                let size = s.size * cam.zoom;
                if size < 1.0 {
                    continue;
                }
                let p = to_point(s.x - s.size / 2.0, s.y - s.size / 2.0);
                let img = iced::advanced::image::Image::new(self.app.handles[s.texture as usize % self.app.handles.len()].clone())
                    .rotation(Radians(s.rotation.to_radians()));
                frame.draw_image(Rectangle::new(p, Size::new(size, size)), img);
            }
            for l in &scene.lights {
                if l.x + l.radius < x0 || l.x - l.radius > x1 || l.y + l.radius < y0 || l.y - l.radius > y1 {
                    continue;
                }
                let poly = light_polygon(l, 32);
                let path = Path::new(|b| {
                    b.move_to(to_point(poly[0].0, poly[0].1));
                    for &(x, y) in &poly[1..] {
                        b.line_to(to_point(x, y));
                    }
                    b.close();
                });
                frame.fill(&path, Color::from_rgba8(255, 190, 90, 0.18));
            }
        }

        let stroke = Stroke::default()
            .with_width((0.15 * cam.zoom).max(1.0))
            .with_color(Color::from_rgb8(43, 43, 43));
        for w in scene.walls.iter().filter(|w| w.intersects(x0, y0, x1, y1)) {
            let path = Path::new(|b| {
                b.move_to(to_point(w.points[0].0, w.points[0].1));
                for &(x, y) in &w.points[1..] {
                    b.line_to(to_point(x, y));
                }
            });
            frame.stroke(&path, stroke);
        }
        self.app.last_cpu.set((t0.elapsed().as_secs_f32() * 1000.0, visible));
        vec![frame.into_geometry()]
    }
}

struct MapShader {
    camera: Camera,
}

impl shader::Program<Message> for MapShader {
    type State = ();
    type Primitive = MapPrimitive;

    fn draw(&self, _: &(), _: mouse::Cursor, _: Rectangle) -> MapPrimitive {
        MapPrimitive { camera: self.camera }
    }
}

#[derive(Debug)]
struct MapPrimitive {
    camera: Camera,
}

impl shader::Primitive for MapPrimitive {
    type Pipeline = MapPipeline;

    fn prepare(
        &self,
        pipeline: &mut MapPipeline,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        _viewport: &shader::Viewport,
    ) {
        pipeline.0.update_camera(queue, CameraUniform::new(self.camera, (bounds.width, bounds.height)));
    }

    fn draw(&self, pipeline: &MapPipeline, pass: &mut wgpu::RenderPass<'_>) -> bool {
        pipeline.0.draw(pass);
        true
    }
}

struct MapPipeline(MapGpu);

impl shader::Pipeline for MapPipeline {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let (scene, atlas) = SHARED.get().unwrap();
        Self(MapGpu::new(device, queue, format, atlas, scene))
    }
}

fn main() -> iced::Result {
    iced::application(App::new, App::update, App::view)
        .subscription(App::subscription)
        .window_size(Size::new(1600.0, 900.0))
        .run()
}
