//! Prints a synthetic map (coloured terrain, no assets) as a poster PDF,
//! to look at the result: `cargo run -p mapsloth-export-pdf --example
//! sample_poster -- <out.pdf> [cols rows] [double]`.

use std::{env, path::PathBuf};

use mapsloth_application::{
    ports::{AssetError, AssetImages, DecodedImage, NoAssets},
    print::{
        bake::{PrintBaker, player_copy},
        layout::{Grouping, PrintLevel, PrintSettings, plan},
    },
};
use mapsloth_domain::{
    color::Color,
    geometry::Point,
    id::{LayerId, SceneId},
    scene::{ContentHash, Grid, Layer, LayerKind, Scene},
    terrain::Terrain,
};
use mapsloth_export_pdf::PdfPrintWriter;
use mapsloth_plugin_api::PrintWriter;

struct NoImages;

impl AssetImages for NoImages {
    fn decode(&self, h: &ContentHash, _: u32) -> Result<DecodedImage, AssetError> {
        Err(AssetError::UnknownAsset(h.clone()))
    }
}

/// A map of `w` × `h` cells with diagonal colour bands, so seams show.
fn map(w: f64, h: f64, a: Color, b: Color) -> Scene {
    let mut s = Scene::new(
        SceneId(1),
        "Sample",
        Grid::default(),
        Point::new(w, h),
        vec![Layer::new(LayerId(1), "Floor", LayerKind::Raster)],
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
    s
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let out = PathBuf::from(args.get(1).map_or("sample.pdf", String::as_str));
    let cols: f64 = args.get(2).and_then(|a| a.parse().ok()).unwrap_or(20.0);
    let rows: f64 = args.get(3).and_then(|a| a.parse().ok()).unwrap_or(14.0);
    let double = args.iter().any(|a| a == "double");

    let front = map(
        cols,
        rows,
        Color::rgb(200, 180, 140),
        Color::rgb(120, 150, 110),
    );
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
    };
    let backs = if double {
        vec![level(1, "Back", &back)]
    } else {
        vec![]
    };
    let settings = PrintSettings::default();
    let plan = plan(
        &[level(0, "Front", &front)],
        &backs,
        Grouping::Together,
        &settings,
    )
    .expect("laying out");
    let mut baker = PrintBaker::new(&NoAssets, &NoImages, 150, true);
    baker.add_level(0, player_copy(&front, front.level.id).expect("front level"));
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
        .write(&plan.pages(), &baker, &out, &mut |_, _| {})
        .expect("writing");
    println!("wrote {}", out.display());
}
