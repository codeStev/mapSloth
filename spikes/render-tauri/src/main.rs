//! Render benchmark: Tauri 2 (system WebView) with a WebGL2 map renderer.
//!
//! Rust generates the scene and atlas and serves them as raw binary IPC
//! responses; `ui/main.js` uploads everything to the GPU once and renders
//! sprites, walls and lights instanced (same shaders as the GL renderer).
//! JavaScript measures frames and sends the samples back for the report.

use std::sync::Mutex;

use bench_common::{Atlas, Driver, env, gpu};
use serde::Deserialize;
use tauri::{AppHandle, State, ipc::Response};

struct Bench {
    scene: Vec<u8>,
    atlas: Atlas,
    sprites: usize,
    driver: Mutex<Driver>,
}

/// Header (4 x u32: sprites, lights, wall segments, 0), then sprite instances,
/// light instances and wall segments (x0, y0, x1, y1 as f32).
fn encode_scene(scene: &bench_common::Scene, atlas: &Atlas) -> Vec<u8> {
    let sprites = gpu::sprite_instances(scene, atlas);
    let lights = gpu::light_instances(scene);
    let segments: Vec<[f32; 4]> = scene
        .walls
        .iter()
        .flat_map(|w| w.points.windows(2).map(|p| [p[0].0, p[0].1, p[1].0, p[1].1]))
        .collect();
    let mut out = Vec::new();
    for n in [sprites.len(), lights.len(), segments.len(), 0] {
        out.extend_from_slice(&(n as u32).to_le_bytes());
    }
    out.extend_from_slice(bytemuck::cast_slice(&sprites));
    out.extend_from_slice(bytemuck::cast_slice(&lights));
    out.extend_from_slice(bytemuck::cast_slice(&segments));
    out
}

#[tauri::command]
fn config(state: State<Bench>) -> serde_json::Value {
    let (w, h) = state.atlas.pages[0].dimensions();
    serde_json::json!({
        "pages": state.atlas.pages.len(),
        "pageWidth": w,
        "pageHeight": h,
        "tile": state.atlas.tile,
        "phaseSecs": state.driver.lock().unwrap().phase_secs(),
        "interactive": env("INTERACTIVE", 0) == 1,
        "verify": env("VERIFY", 0) == 1,
    })
}

#[tauri::command]
fn scene(state: State<Bench>) -> Response {
    Response::new(state.scene.clone())
}

#[tauri::command]
fn page(state: State<Bench>, index: usize) -> Response {
    Response::new(state.atlas.pages[index].as_raw().clone())
}

#[tauri::command]
fn verify(msg: String) {
    println!("verify: {msg}");
}

#[derive(Deserialize)]
struct Samples {
    interval: Vec<Vec<f32>>,
    cpu: Vec<Vec<f32>>,
}

#[tauri::command]
fn report(app: AppHandle, state: State<Bench>, samples: Samples) {
    let mut d = state.driver.lock().unwrap();
    for (phase, (iv, cpu)) in samples.interval.iter().zip(&samples.cpu).enumerate() {
        for (&i, &c) in iv.iter().zip(cpu) {
            d.push_sample(phase, i, c, state.sprites);
        }
    }
    d.finish();
    app.exit(0);
}

fn main() {
    let map = bench_common::standard_scene();
    let atlas = Atlas::from_env();
    let bench = Bench {
        scene: encode_scene(&map, &atlas),
        sprites: map.sprites.len(),
        atlas,
        driver: Mutex::new(Driver::new("tauri 2 + WebGL2 (WebKitGTK)")),
    };
    tauri::Builder::default()
        .manage(bench)
        .invoke_handler(tauri::generate_handler![config, scene, page, verify, report])
        .run(tauri::generate_context!())
        .expect("tauri app");
}
