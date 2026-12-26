//! Prints a synthetic map (coloured terrain, no assets) as a poster PDF,
//! to look at the result: `cargo run -p mapsloth-export-pdf --example
//! sample_poster -- <out.pdf> [cols rows] [double] [grey|ink] [walls] [roof]`.
//! With `roof`, two roofs on an Overhead layer are printed as an overlay.

use std::{env, path::PathBuf};

use mapsloth_application::{
    ports::{AssetError, AssetImages, DecodedImage, NoAssets},
    print::{
        bake::{PrintBaker, PrintLook, player_copy},
        layout::{Grouping, PrintJob, PrintLevel, PrintSettings, plan},
        overlay::{OverlayLevel, pieces, roof_copy, without_roof},
        tone::ColourMode,
    },
};
use mapsloth_domain::{
    color::Color,
    door::{Door, DoorKind, DoorState},
    fill::Fill,
    geometry::Point,
    id::{DoorId, FillId, LayerId, SceneId, WallId},
    opaque::Opaque,
    scene::{ContentHash, Grid, Layer, LayerKind, Scene},
    terrain::Terrain,
    wall::{Blocking, Wall},
};
use mapsloth_export_pdf::PdfPrintWriter;
use mapsloth_plugin_api::PrintWriter;

/// Every asset is a reddish-brown tile with a darker edge (roof shingles).
struct Shingles;

impl AssetImages for Shingles {
    fn decode(&self, _: &ContentHash, _: u32) -> Result<DecodedImage, AssetError> {
        let (w, h) = (8u32, 8u32);
        let rgba = (0..w * h)
            .flat_map(|i| {
                let edge = i % w == 0 || i / w == 0;
                if edge {
                    [90, 40, 30, 255]
                } else {
                    [160, 80, 55, 255]
                }
            })
            .collect();
        Ok(DecodedImage {
            width: w,
            height: h,
            rgba,
        })
    }
}

fn roof_fill(id: u128, x0: f64, y0: f64, x1: f64, y1: f64) -> Fill {
    Fill {
        id: FillId(id),
        layer: LayerId(2),
        polygon: vec![
            Point::new(x0, y0),
            Point::new(x1, y0),
            Point::new(x1, y1),
            Point::new(x0, y1),
        ],
        texture: ContentHash::parse(&format!("sha256-{}", "ab".repeat(32))).expect("hash"),
        scale: 1.0,
        rotation: 0.0,
        shade: 0.0,
        tint: None,
        opaque: Opaque::default(),
    }
}

/// A map of `w` × `h` cells with diagonal colour bands, so seams show.
fn map(w: f64, h: f64, a: Color, b: Color) -> Scene {
    let mut s = Scene::new(
        SceneId(1),
        "Sample",
        Grid::default(),
        Point::new(w, h),
        vec![
            Layer::new(LayerId(1), "Floor", LayerKind::Raster),
            Layer::new(LayerId(2), "Roofs", LayerKind::Overhead),
        ],
    );
    let mut t = Terrain::with_slots(s.size, 2);
    t.colors[0] = Some(a);
    t.colors[1] = Some(b);
    for y in 0..t.height {
        for x in 0..t.width {
            let i = t.index(x, y);
            let k = (((x + y) / t.samples_per_cell) % 6) as u8;
            let w = if k < 3 { 255 } else { 0 };
            t.sample_mut(i).copy_from_slice(&[255 - w, w]);
        }
    }
    s.terrain = Some(t);
    // A room with a door in its bottom wall.
    let (x0, y0, x1, y1) = (2.0, 2.0, w - 3.0, h - 3.0);
    s.walls.push(Wall {
        id: WallId(1),
        points: vec![
            Point::new(x0, y1),
            Point::new(x0, y0),
            Point::new(x1, y0),
            Point::new(x1, y1),
            Point::new(x0, y1),
        ],
        blocks: Blocking::WALL,
        levels: Vec::new(),
        style: None,
        thickness: None,
        shadow: false,
        one_way: None,
        proximity: None,
        opaque: Opaque::default(),
    });
    let bottom = x1 - x0;
    s.doors.push(Door {
        id: DoorId(1),
        wall: WallId(1),
        segment: 3,
        span: (0.5 - 1.0 / bottom, 0.5),
        kind: DoorKind::Door,
        state: DoorState::Closed,
        art: None,
        animation: Default::default(),
        sound: None,
        opaque: Opaque::default(),
    });
    s
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let out = PathBuf::from(args.get(1).map_or("sample.pdf", String::as_str));
    let cols: f64 = args.get(2).and_then(|a| a.parse().ok()).unwrap_or(20.0);
    let rows: f64 = args.get(3).and_then(|a| a.parse().ok()).unwrap_or(14.0);
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let double = has("double");
    let look = PrintLook {
        dpi: 150,
        grid: true,
        colour: if has("ink") {
            ColourMode::InkSaving
        } else if has("grey") {
            ColourMode::Greyscale
        } else {
            ColourMode::Colour
        },
        wall_lines: has("walls"),
    };

    let mut front = map(
        cols,
        rows,
        Color::rgb(200, 180, 140),
        Color::rgb(120, 150, 110),
    );
    let roof = has("roof");
    if roof {
        // A small roof and one larger than an A4 sheet.
        front.fills.push(roof_fill(1, 1.0, 1.0, 4.0, 3.0));
        front
            .fills
            .push(roof_fill(2, 6.0, 2.0, cols - 2.0, rows - 2.0));
    }
    let back = map(
        cols - 4.0,
        rows - 2.0,
        Color::rgb(150, 160, 200),
        Color::rgb(200, 140, 140),
    );
    let level = |key, name: &str, s: &Scene| PrintLevel {
        key,
        name: name.into(),
        width: s.size.x,
        height: s.size.y,
        cell: 25.4,
    };
    let backs = if double {
        vec![level(1, "Back", &back)]
    } else {
        vec![]
    };
    let settings = PrintSettings::default();
    let front_copy = player_copy(&front, front.level.id).expect("front level");
    let mut overlays = Vec::new();
    let mut baker = PrintBaker::new(&NoAssets, &Shingles, look);
    if roof {
        let roof = roof_copy(&front, front.level.id).expect("roof");
        overlays.push(OverlayLevel {
            base: None,
            cell: 25.4,
            key: 2,
            name: "Roof".into(),
            over: "Front".into(),
            base_width: cols,
            base_height: rows,
            pieces: pieces(&roof, &NoAssets, &Shingles),
        });
        baker.add_overlay(2, roof);
        baker.add_level(0, without_roof(front_copy));
    } else {
        baker.add_level(0, front_copy);
    }
    let job = PrintJob {
        front: vec![level(0, "Front", &front)],
        back: backs,
        grouping: Grouping::Together,
        by_hand: Vec::new(),
        overlays,
    };
    let plan = plan(&job, &settings).expect("laying out");
    baker.add_level(1, player_copy(&back, back.level.id).expect("back level"));
    let poster = &plan.posters[0];
    println!(
        "{}: {} sheets of {:.0} × {:.0} mm",
        poster.result_name,
        plan.sheets(),
        poster.grid.paper.width,
        poster.grid.paper.height
    );
    PdfPrintWriter
        .write(&plan.pages(), &baker, &out, &mut |_, _| Ok(()))
        .expect("writing");
    println!("wrote {}", out.display());
}
