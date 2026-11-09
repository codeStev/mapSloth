//! Render benchmark: egui/eframe 0.37 (wgpu backend).
//!
//! MODE=native  rotated textured meshes rebuilt each frame with egui's painter
//! MODE=custom  GPU-resident instances drawn through an egui_wgpu paint
//!              callback (one draw call), additive lights; walls via painter

mod gpu_renderer;

use std::time::Instant;

use bench_common::{Atlas, Camera, Driver, Scene, Tick, gpu::CameraUniform, light_polygon, sprite_corners};
use egui_wgpu::wgpu;
use eframe::egui::{
    self, Color32, ColorImage, Mesh, Pos2, Rect, Shape, Stroke, TextureHandle, TextureOptions,
    epaint::Vertex, pos2,
};
use gpu_renderer::MapGpu;

#[derive(PartialEq)]
enum Mode {
    Native,
    Custom,
}

struct App {
    mode: Mode,
    scene: Scene,
    atlas: Atlas,
    pages: Vec<TextureHandle>,
    driver: Driver,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mode = if std::env::var("MODE").as_deref() == Ok("custom") { Mode::Custom } else { Mode::Native };
        let scene = bench_common::standard_scene();
        let atlas = Atlas::from_env();
        let mut pages = Vec::new();
        if mode == Mode::Native {
            let options = TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..TextureOptions::LINEAR };
            for (i, page) in atlas.pages.iter().enumerate() {
                let (w, h) = page.dimensions();
                let img = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], page.as_raw());
                pages.push(cc.egui_ctx.load_texture(format!("page{i}"), img, options));
            }
        } else {
            let rs = cc.wgpu_render_state.as_ref().expect("wgpu backend");
            let gpu = MapGpu::new(&rs.device, &rs.queue, rs.target_format, &atlas, &scene);
            rs.renderer.write().callback_resources.insert(gpu);
        }
        let name = if mode == Mode::Native { "egui native painter" } else { "egui + custom wgpu callback" };
        Self { mode, scene, atlas, pages, driver: Driver::new(name) }
    }

    fn paint_native(&self, painter: &egui::Painter, rect: Rect, cam: Camera) -> usize {
        let vp = (rect.width(), rect.height());
        let (x0, y0, x1, y1) = cam.visible(vp);
        let visible = self.scene.query(x0, y0, x1, y1);
        let to_pos = |x: f32, y: f32| {
            let (sx, sy) = cam.to_screen(vp, x, y);
            pos2(rect.min.x + sx, rect.min.y + sy)
        };
        let mut shapes = Vec::new();
        let mut mesh: Option<Mesh> = None;
        let mut page = u32::MAX;
        for &i in &visible {
            let s = &self.scene.sprites[i as usize];
            if s.size * cam.zoom < 1.0 {
                continue;
            }
            let r = self.atlas.regions[s.texture as usize % self.atlas.regions.len()];
            if r.page != page {
                shapes.extend(mesh.take().map(Shape::mesh));
                mesh = Some(Mesh::with_texture(self.pages[r.page as usize].id()));
                page = r.page;
            }
            let m = mesh.as_mut().unwrap();
            let base = m.vertices.len() as u32;
            let uvs = [
                (r.uv_min[0], r.uv_min[1]),
                (r.uv_max[0], r.uv_min[1]),
                (r.uv_max[0], r.uv_max[1]),
                (r.uv_min[0], r.uv_max[1]),
            ];
            for (&(x, y), (u, v)) in sprite_corners(s).iter().zip(uvs) {
                m.vertices.push(Vertex { pos: to_pos(x, y), uv: pos2(u, v), color: Color32::WHITE });
            }
            m.indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        shapes.extend(mesh.map(Shape::mesh));
        shapes.extend(self.wall_shapes(cam, rect));
        for l in &self.scene.lights {
            if l.x + l.radius < x0 || l.x - l.radius > x1 || l.y + l.radius < y0 || l.y - l.radius > y1 {
                continue;
            }
            let pts = light_polygon(l, 32).into_iter().map(|(x, y)| to_pos(x, y)).collect();
            shapes.push(Shape::convex_polygon(pts, Color32::from_rgba_unmultiplied(255, 190, 90, 46), Stroke::NONE));
        }
        painter.extend(shapes);
        visible.len()
    }

    fn wall_shapes(&self, cam: Camera, rect: Rect) -> Vec<Shape> {
        let vp = (rect.width(), rect.height());
        let (x0, y0, x1, y1) = cam.visible(vp);
        let stroke = Stroke::new((0.15 * cam.zoom).max(1.0), Color32::from_gray(43));
        self.scene
            .walls
            .iter()
            .filter(|w| w.intersects(x0, y0, x1, y1))
            .map(|w| {
                let pts: Vec<Pos2> = w
                    .points
                    .iter()
                    .map(|&(x, y)| {
                        let (sx, sy) = cam.to_screen(vp, x, y);
                        pos2(rect.min.x + sx, rect.min.y + sy)
                    })
                    .collect();
                Shape::line(pts, stroke)
            })
            .collect()
    }
}

struct CameraCallback(CameraUniform);

impl egui_wgpu::CallbackTrait for CameraCallback {
    fn prepare(
        &self,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &egui_wgpu::ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        resources.get::<MapGpu>().unwrap().update_camera(queue, self.0);
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &egui_wgpu::CallbackResources,
    ) {
        resources.get::<MapGpu>().unwrap().draw(pass);
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let cam = match self.driver.tick() {
            Tick::Draw(cam) => cam,
            Tick::Done => {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
        };
        let t0 = Instant::now();
        let rect = ui.max_rect();
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, Color32::from_rgb(0x1e, 0x2a, 0x1e));
        let visible = match self.mode {
            Mode::Native => self.paint_native(&painter, rect, cam),
            Mode::Custom => {
                let uniform = CameraUniform::new(cam, (rect.width(), rect.height()));
                painter.add(egui_wgpu::Callback::new_paint_callback(rect, CameraCallback(uniform)));
                painter.extend(self.wall_shapes(cam, rect));
                self.scene.sprites.len()
            }
        };
        self.driver.record_cpu(t0.elapsed().as_secs_f32() * 1000.0, visible);

        let hud = format!("{:.0} fps | zoom {:.1} px/cell", self.driver.fps, cam.zoom);
        painter.text(rect.min + egui::vec2(8.0, 8.0), egui::Align2::LEFT_TOP, hud, egui::FontId::monospace(14.0), Color32::WHITE);
        ui.ctx().request_repaint();
    }
}

fn main() -> eframe::Result {
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1600.0, 900.0]),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    if bench_common::env("VSYNC", 1) == 0 {
        options.wgpu_options.surface.present_mode = wgpu::PresentMode::AutoNoVsync;
    }
    eframe::run_native("render-egui", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}
