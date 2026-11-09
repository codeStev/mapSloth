//! Asset index over `.dungeondraft_pack` files (read-only) or a synthetic
//! fallback, plus decoding of single assets into square RGBA images.

use std::{
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::Instant,
};

use bench_common::image::{RgbaImage, imageops};

pub struct AssetEntry {
    pub pack: u16,
    pub path: String,
    /// Lowercase file stem, for search and display.
    pub name: String,
    offset: u64,
    size: u64,
}

pub struct AssetIndex {
    packs: Vec<PathBuf>,
    pub entries: Vec<AssetEntry>,
    synthetic: bool,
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

impl AssetIndex {
    /// Indexes `PACKS_DIR` if set, otherwise `SYNTHETIC_ASSETS` (default 20000)
    /// generated assets.
    pub fn from_env() -> Self {
        let t0 = Instant::now();
        let index = match std::env::var("PACKS_DIR") {
            Ok(dir) => Self::scan(dir.as_ref()),
            Err(_) => Self::synthetic(bench_common::env("SYNTHETIC_ASSETS", 20_000)),
        };
        println!(
            "assets: {} indexed in {:.0} ms ({})",
            index.entries.len(),
            t0.elapsed().as_secs_f32() * 1000.0,
            if index.synthetic { "synthetic" } else { "packs" }
        );
        index
    }

    fn synthetic(n: usize) -> Self {
        let entries = (0..n)
            .map(|i| AssetEntry { pack: 0, path: format!("synthetic/{i}"), name: format!("synthetic {i}"), offset: 0, size: 0 })
            .collect();
        Self { packs: Vec::new(), entries, synthetic: true }
    }

    fn scan(dir: &Path) -> Self {
        let mut packs: Vec<PathBuf> = std::fs::read_dir(dir)
            .expect("PACKS_DIR not readable")
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|e| e == "dungeondraft_pack"))
            .collect();
        packs.sort();
        let mut entries = Vec::new();
        for (i, p) in packs.iter().enumerate() {
            let _ = Self::read_table(i as u16, p, &mut entries);
        }
        Self { packs, entries, synthetic: false }
    }

    /// Godot 3 PCK v1 file table.
    fn read_table(pack: u16, path: &Path, out: &mut Vec<AssetEntry>) -> std::io::Result<()> {
        let mut r = BufReader::new(File::open(path)?);
        let mut magic = [0; 4];
        r.read_exact(&mut magic)?;
        if &magic != b"GDPC" {
            return Ok(());
        }
        r.seek(SeekFrom::Current(4 * 4 + 16 * 4))?;
        for _ in 0..read_u32(&mut r)? {
            let len = read_u32(&mut r)? as usize;
            let mut name = vec![0; len];
            r.read_exact(&mut name)?;
            let offset = read_u64(&mut r)?;
            let size = read_u64(&mut r)?;
            r.seek(SeekFrom::Current(16))?;
            let path = String::from_utf8_lossy(&name).trim_end_matches('\0').to_string();
            if path.contains("/textures/objects/") && (path.ends_with(".webp") || path.ends_with(".png")) {
                let name = path.rsplit('/').next().unwrap_or(&path);
                let name = name.rsplit_once('.').map_or(name, |(n, _)| n).replace('_', " ").to_lowercase();
                out.push(AssetEntry { pack, path, name, offset, size });
            }
        }
        Ok(())
    }

    /// Ids of all assets whose name contains every word of `query`.
    pub fn search(&self, query: &str) -> Vec<u32> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        (0..self.entries.len() as u32)
            .filter(|&i| words.iter().all(|w| self.entries[i as usize].name.contains(w.as_str())))
            .collect()
    }

    /// Decodes asset `id` into a `px`-sized square (centered in a square of
    /// its diagonal, so rotation never crops). Straight RGBA.
    pub fn load(&self, id: u32, px: u32) -> RgbaImage {
        if self.synthetic {
            return bench_common::textures::synth(id, px);
        }
        let e = &self.entries[id as usize];
        let read = || -> std::io::Result<Vec<u8>> {
            let mut f = File::open(&self.packs[e.pack as usize])?;
            f.seek(SeekFrom::Start(e.offset))?;
            let mut buf = vec![0; e.size as usize];
            f.read_exact(&mut buf)?;
            Ok(buf)
        };
        let Ok(img) = read().map_err(|_| ()).and_then(|b| bench_common::image::load_from_memory(&b).map_err(|_| ())) else {
            return RgbaImage::new(px, px);
        };
        // Downscale big sources first: much cheaper than resizing the padded square.
        let img = img.thumbnail(px * 2, px * 2).to_rgba8();
        let (w, h) = img.dimensions();
        let diag = ((w * w + h * h) as f32).sqrt().ceil() as u32;
        let mut square = RgbaImage::new(diag, diag);
        imageops::overlay(&mut square, &img, ((diag - w) / 2) as i64, ((diag - h) / 2) as i64);
        imageops::resize(&square, px, px, imageops::FilterType::Triangle)
    }
}
