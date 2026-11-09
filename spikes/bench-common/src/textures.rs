//! Texture sources (synthetic or sampled from real packs) packed into
//! square atlas pages. Pixels are straight (non-premultiplied) RGBA.
//!
//! Atlas pages let frameworks batch many sprites into few draw calls; a
//! batch still breaks whenever consecutive sprites (in draw order) sit on
//! different pages.

use std::{
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::Instant,
};

use image::{RgbaImage, imageops};
use rand::{Rng, SeedableRng, rngs::StdRng, seq::SliceRandom};

use crate::env;

/// Where texture `i` lives: page index and normalized UV rect.
#[derive(Clone, Copy, Debug)]
pub struct AtlasRegion {
    pub page: u32,
    pub uv_min: [f32; 2],
    pub uv_max: [f32; 2],
    /// Pixel rect inside the page: x, y, w, h.
    pub px: [u32; 4],
}

pub struct Atlas {
    pub pages: Vec<RgbaImage>,
    pub regions: Vec<AtlasRegion>,
    pub tile: u32,
    pub page_size: u32,
}

impl Atlas {
    /// Builds the atlas from `UNIQUE` synthetic textures, or from real
    /// textures if `PACKS_DIR` is set. `TILE` (default 256) is the tile size,
    /// `PAGE` (default 8192) the page size in pixels.
    pub fn from_env() -> Self {
        let unique: usize = env("UNIQUE", 200);
        let tile: u32 = env("TILE", 256);
        let page_size: u32 = env("PAGE", 8192);
        let t0 = Instant::now();
        let sources = match std::env::var("PACKS_DIR") {
            Ok(dir) => sample_pack_textures(dir.as_ref(), unique, tile),
            Err(_) => (0..unique as u32).map(|t| synth(t, tile)).collect(),
        };
        let atlas = Self::pack(sources, tile, page_size);
        println!(
            "textures: {} unique, {} page(s) of {}px, built in {:.0} ms",
            atlas.regions.len(),
            atlas.pages.len(),
            page_size,
            t0.elapsed().as_secs_f32() * 1000.0
        );
        atlas
    }

    pub fn pack(sources: Vec<RgbaImage>, tile: u32, page_size: u32) -> Self {
        let per_row = page_size / tile;
        let per_page = (per_row * per_row) as usize;
        let mut pages = Vec::new();
        let mut regions = Vec::new();
        for (i, src) in sources.iter().enumerate() {
            let page = i / per_page;
            if page == pages.len() {
                let remaining = (sources.len() - i).min(per_page) as u32;
                let rows = remaining.div_ceil(per_row);
                // Last page only as tall as needed (keeps memory down).
                let h = if pages.is_empty() && remaining < per_page as u32 {
                    (rows * tile).next_power_of_two().min(page_size)
                } else {
                    page_size
                };
                pages.push(RgbaImage::new(page_size, h));
            }
            let slot = (i % per_page) as u32;
            let (x, y) = ((slot % per_row) * tile, (slot / per_row) * tile);
            imageops::replace(&mut pages[page], src, x as i64, y as i64);
            let (pw, ph) = pages[page].dimensions();
            // Half-texel inset avoids bleeding from neighbors.
            regions.push(AtlasRegion {
                page: page as u32,
                uv_min: [(x as f32 + 0.5) / pw as f32, (y as f32 + 0.5) / ph as f32],
                uv_max: [
                    (x + tile) as f32 / pw as f32 - 0.5 / pw as f32,
                    (y + tile) as f32 / ph as f32 - 0.5 / ph as f32,
                ],
                px: [x, y, tile, tile],
            });
        }
        Self { pages, regions, tile, page_size }
    }
}

/// Blob-like object inside the inscribed circle, so rotation never crops.
pub fn synth(seed: u32, n: u32) -> RgbaImage {
    let mut rng = StdRng::seed_from_u64(seed as u64);
    let (r, g, b) = (
        rng.random_range(60..220) as f32,
        rng.random_range(60..220) as f32,
        rng.random_range(40..180) as f32,
    );
    let lobes: Vec<(f32, f32)> = (0..rng.random_range(3..7))
        .map(|_| (rng.random_range(0.05..0.18), rng.random_range(0.0..6.28)))
        .collect();
    let c = n as f32 / 2.0;
    RgbaImage::from_fn(n, n, |x, y| {
        let dx = (x as f32 + 0.5 - c) / c;
        let dy = (y as f32 + 0.5 - c) / c;
        let d = (dx * dx + dy * dy).sqrt();
        let a = dy.atan2(dx);
        let edge = 0.7
            + lobes
                .iter()
                .enumerate()
                .map(|(k, (amp, ph))| amp * ((k as f32 + 2.0) * a + ph).sin())
                .sum::<f32>();
        let alpha = ((edge.min(0.95) - d) * n as f32 * 0.25).clamp(0.0, 1.0);
        let shade = 1.0 - d * 0.5 + ((dx * 13.0).sin() * (dy * 11.0).cos()) * 0.08;
        let p = |v: f32| (v * shade).clamp(0.0, 255.0) as u8;
        image::Rgba([p(r), p(g), p(b), (alpha * 255.0) as u8])
    })
}

struct PckEntry {
    pack: usize,
    path: String,
    offset: u64,
    size: u64,
}

fn read_u32(r: &mut impl Read) -> std::io::Result<u32> {
    let mut b = [0; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

fn read_u64(r: &mut impl Read) -> std::io::Result<u64> {
    let mut b = [0; 8];
    r.read_exact(&mut b)?;
    Ok(u64::from_le_bytes(b))
}

/// File table of a Godot 3 PCK v1 (`.dungeondraft_pack`).
fn read_pck_table(pack: usize, path: &Path) -> std::io::Result<Vec<PckEntry>> {
    let mut r = BufReader::new(File::open(path)?);
    let mut magic = [0; 4];
    r.read_exact(&mut magic)?;
    if &magic != b"GDPC" {
        return Ok(Vec::new());
    }
    r.seek(SeekFrom::Current(4 * 4 + 16 * 4))?;
    let count = read_u32(&mut r)?;
    let mut out = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let len = read_u32(&mut r)? as usize;
        let mut name = vec![0; len];
        r.read_exact(&mut name)?;
        let offset = read_u64(&mut r)?;
        let size = read_u64(&mut r)?;
        r.seek(SeekFrom::Current(16))?;
        let path = String::from_utf8_lossy(&name).trim_end_matches('\0').to_string();
        out.push(PckEntry { pack, path, offset, size });
    }
    Ok(out)
}

/// Index all packs in `dir`, decode `n` sampled object textures (seeded,
/// in parallel) into `px`-sized squares. Read-only; nothing is written.
pub fn sample_pack_textures(dir: &Path, n: usize, px: u32) -> Vec<RgbaImage> {
    let t0 = Instant::now();
    let mut packs: Vec<PathBuf> = std::fs::read_dir(dir)
        .expect("PACKS_DIR not readable")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "dungeondraft_pack"))
        .collect();
    packs.sort();
    let mut entries: Vec<PckEntry> = packs
        .iter()
        .enumerate()
        .flat_map(|(i, p)| read_pck_table(i, p).unwrap_or_default())
        .filter(|e| {
            e.path.contains("/textures/objects/")
                && (e.path.ends_with(".webp") || e.path.ends_with(".png"))
        })
        .collect();
    let indexed = entries.len();
    let t_index = t0.elapsed();
    entries.shuffle(&mut StdRng::seed_from_u64(7));
    entries.truncate(n);

    let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
    let chunk = entries.len().div_ceil(workers).max(1);
    let images: Vec<RgbaImage> = std::thread::scope(|s| {
        entries
            .chunks(chunk)
            .map(|part| {
                let packs = &packs;
                s.spawn(move || {
                    part.iter()
                        .map(|e| {
                            let mut f = File::open(&packs[e.pack]).unwrap();
                            f.seek(SeekFrom::Start(e.offset)).unwrap();
                            let mut buf = vec![0; e.size as usize];
                            f.read_exact(&mut buf).unwrap();
                            let img = image::load_from_memory(&buf)
                                .map(|i| i.to_rgba8())
                                .unwrap_or_else(|_| RgbaImage::new(1, 1));
                            fit_square(&img, px)
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect()
    });
    println!(
        "packs: {} files, indexed {indexed} object textures in {:.0} ms, decoded {} in {:.0} ms",
        packs.len(),
        t_index.as_secs_f32() * 1000.0,
        images.len(),
        (t0.elapsed() - t_index).as_secs_f32() * 1000.0
    );
    images
}

/// Centers the image in a square of its diagonal (so rotation never crops)
/// and scales it to `px`.
fn fit_square(img: &RgbaImage, px: u32) -> RgbaImage {
    let (w, h) = img.dimensions();
    let diag = ((w * w + h * h) as f32).sqrt().ceil() as u32;
    let mut square = RgbaImage::new(diag, diag);
    imageops::overlay(&mut square, img, ((diag - w) / 2) as i64, ((diag - h) / 2) as i64);
    imageops::resize(&square, px, px, imageops::FilterType::Triangle)
}
