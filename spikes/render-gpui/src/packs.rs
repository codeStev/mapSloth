//! Minimal read-only reader for `.dungeondraft_pack` files (Godot 3 PCK v1),
//! used to benchmark with real object textures. Nothing is written to disk.

use std::{
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::Instant,
};

use image::{RgbaImage, imageops};
use rand::{SeedableRng, rngs::StdRng, seq::SliceRandom};

struct Entry {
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

/// File table of one PCK: magic, format, version (3 u32), 16 reserved u32,
/// count, then per file: path len, path, offset u64, size u64, md5[16].
fn read_table(pack: usize, path: &Path) -> std::io::Result<Vec<Entry>> {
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
        out.push(Entry { pack, path, offset, size });
    }
    Ok(out)
}

/// Index all packs in `dir`, then decode `n` randomly sampled object
/// textures into square, premultiplied BGRA images of `px` size.
pub fn sample_textures(dir: &Path, n: usize, px: u32) -> Vec<RgbaImage> {
    let t0 = Instant::now();
    let mut packs: Vec<PathBuf> = std::fs::read_dir(dir)
        .expect("PACKS_DIR not readable")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "dungeondraft_pack"))
        .collect();
    packs.sort();
    let mut entries: Vec<Entry> = packs
        .iter()
        .enumerate()
        .flat_map(|(i, p)| read_table(i, p).unwrap_or_default())
        .filter(|e| {
            e.path.contains("/textures/objects/")
                && (e.path.ends_with(".webp") || e.path.ends_with(".png"))
        })
        .collect();
    let t_index = t0.elapsed();
    let indexed = entries.len();
    entries.shuffle(&mut StdRng::seed_from_u64(7));
    entries.truncate(n);

    // Decode in parallel; one file handle per worker and pack.
    let t1 = Instant::now();
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
    let chunk = entries.len().div_ceil(workers).max(1);
    let results: Vec<(RgbaImage, (u32, u32), u64)> = std::thread::scope(|s| {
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
                            let dims = img.dimensions();
                            (to_square_bgra(&img, px), dims, e.size)
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect()
    });
    let t_decode = t1.elapsed();

    let bytes: u64 = results.iter().map(|r| r.2).sum();
    let max_dim = results.iter().map(|r| r.1.0.max(r.1.1)).max().unwrap_or(0);
    let avg_px = results.iter().map(|r| (r.1.0 * r.1.1) as u64).sum::<u64>()
        / results.len().max(1) as u64;
    println!(
        "packs: {} files, indexed {indexed} object textures in {:.0} ms",
        packs.len(),
        t_index.as_secs_f32() * 1000.0
    );
    println!(
        "packs: decoded {} textures ({:.1} MB compressed, avg {:.0}x{:.0} px equiv, max {max_dim} px) in {:.0} ms on {workers} threads",
        results.len(),
        bytes as f32 / 1e6,
        (avg_px as f32).sqrt(),
        (avg_px as f32).sqrt(),
        t_decode.as_secs_f32() * 1000.0
    );
    results.into_iter().map(|r| r.0).collect()
}

/// Fit into a square of the image's diagonal (so rotation never crops),
/// scale to `px`, and convert to premultiplied BGRA for GPUI.
fn to_square_bgra(img: &RgbaImage, px: u32) -> RgbaImage {
    let (w, h) = img.dimensions();
    let diag = ((w * w + h * h) as f32).sqrt().ceil() as u32;
    let mut square = RgbaImage::new(diag, diag);
    imageops::overlay(&mut square, img, ((diag - w) / 2) as i64, ((diag - h) / 2) as i64);
    let mut out = imageops::resize(&square, px, px, imageops::FilterType::Triangle);
    for p in out.pixels_mut() {
        let a = p[3] as u32;
        let [r, g, b] = [p[0], p[1], p[2]].map(|c| (c as u32 * a / 255) as u8);
        *p = image::Rgba([b, g, r, p[3]]);
    }
    out
}
