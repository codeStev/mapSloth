//! Synthetic textures with LOD levels and a pre-rotated, LRU-bounded cache.
//!
//! GPUI's `paint_image` has no rotation, so rotated sprites are drawn from
//! CPU-rotated copies, quantized into rotation buckets.

use std::{collections::HashMap, sync::Arc, time::Instant};

use gpui::RenderImage;
use image::{Frame, RgbaImage};
use rand::{Rng, SeedableRng, rngs::StdRng};
use smallvec::SmallVec;

pub const LODS: [u32; 4] = [256, 128, 64, 32];

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    texture: u32,
    lod: u8,
    bucket: u16,
}

struct Entry {
    image: Arc<RenderImage>,
    bytes: usize,
    last_used: u64,
}

pub struct TextureCache {
    /// Unrotated base images: `base[texture][lod]`, raw BGRA (premultiplied).
    base: Vec<[RgbaImage; 4]>,
    base_images: Vec<[Arc<RenderImage>; 4]>,
    buckets: u16,
    rotated: HashMap<Key, Entry>,
    rotated_bytes: usize,
    budget_bytes: usize,
    gen_budget_ms: f32,
    frame: u64,
    frame_gen_ms: f32,
    frame_misses: u32,
    evicted: Vec<Arc<RenderImage>>,
    pub total_generated: u64,
    pub total_evicted: u64,
}

impl TextureCache {
    /// `sources`: one square, premultiplied BGRA image of `LODS[0]` px per texture.
    pub fn new(
        sources: Vec<RgbaImage>,
        buckets: u16,
        budget_bytes: usize,
        gen_budget_ms: f32,
    ) -> Self {
        let base: Vec<[RgbaImage; 4]> = sources
            .into_iter()
            .map(|full| {
                [
                    full.clone(),
                    downscale(&full, LODS[1]),
                    downscale(&full, LODS[2]),
                    downscale(&full, LODS[3]),
                ]
            })
            .collect();
        let base_images = base
            .iter()
            .map(|lods| lods.clone().map(to_render_image))
            .collect();
        Self {
            base,
            base_images,
            buckets: buckets.max(1),
            rotated: HashMap::new(),
            rotated_bytes: 0,
            budget_bytes,
            gen_budget_ms,
            frame: 0,
            frame_gen_ms: 0.0,
            frame_misses: 0,
            evicted: Vec::new(),
            total_generated: 0,
            total_evicted: 0,
        }
    }

    pub fn begin_frame(&mut self) {
        self.frame += 1;
        self.frame_gen_ms = 0.0;
        self.frame_misses = 0;
    }

    /// (texture misses served by a fallback, ms spent generating) this frame.
    pub fn frame_counters(&self) -> (u32, f32) {
        (self.frame_misses, self.frame_gen_ms)
    }

    pub fn cached_count(&self) -> usize {
        self.rotated.len()
    }

    pub fn cached_bytes(&self) -> usize {
        self.rotated_bytes
    }

    pub fn take_evicted(&mut self) -> Vec<Arc<RenderImage>> {
        std::mem::take(&mut self.evicted)
    }

    pub fn get(&mut self, texture: u32, rotation_deg: f32, device_px: f32) -> Arc<RenderImage> {
        let lod = LODS
            .iter()
            .rposition(|&l| l as f32 >= device_px)
            .unwrap_or(0) as u8;
        let bucket = ((rotation_deg.rem_euclid(360.0) / 360.0 * self.buckets as f32).round()
            as u16)
            % self.buckets;
        if bucket == 0 {
            return self.base_images[texture as usize][lod as usize].clone();
        }
        let key = Key {
            texture,
            lod,
            bucket,
        };
        let frame = self.frame;
        if let Some(e) = self.rotated.get_mut(&key) {
            e.last_used = frame;
            return e.image.clone();
        }
        if self.frame_gen_ms >= self.gen_budget_ms {
            self.frame_misses += 1;
            return self.base_images[texture as usize][lod as usize].clone();
        }

        let t0 = Instant::now();
        let angle = bucket as f32 / self.buckets as f32 * std::f32::consts::TAU;
        let img = rotate(&self.base[texture as usize][lod as usize], angle);
        let bytes = img.as_raw().len();
        let image = to_render_image(img);
        self.rotated.insert(
            key,
            Entry {
                image: image.clone(),
                bytes,
                last_used: frame,
            },
        );
        self.rotated_bytes += bytes;
        self.total_generated += 1;
        self.frame_gen_ms += t0.elapsed().as_secs_f32() * 1000.0;
        self.evict_over_budget();
        image
    }

    fn evict_over_budget(&mut self) {
        if self.rotated_bytes <= self.budget_bytes {
            return;
        }
        let mut entries: Vec<(Key, u64)> = self
            .rotated
            .iter()
            .map(|(k, e)| (*k, e.last_used))
            .collect();
        entries.sort_unstable_by_key(|&(_, used)| used);
        let target = self.budget_bytes * 9 / 10;
        for (key, used) in entries {
            if self.rotated_bytes <= target || used == self.frame {
                break;
            }
            if let Some(e) = self.rotated.remove(&key) {
                self.rotated_bytes -= e.bytes;
                self.evicted.push(e.image);
                self.total_evicted += 1;
            }
        }
    }
}

fn to_render_image(img: RgbaImage) -> Arc<RenderImage> {
    Arc::new(RenderImage::new(SmallVec::from_elem(Frame::new(img), 1)))
}

/// Blob-like object inside the inscribed circle, so rotation never crops.
/// Stored as premultiplied BGRA, which GPUI's sprite atlas expects.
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
        let p = |v: f32| (v * shade * alpha).clamp(0.0, 255.0) as u8;
        image::Rgba([p(b), p(g), p(r), (alpha * 255.0) as u8])
    })
}

pub fn downscale(img: &RgbaImage, n: u32) -> RgbaImage {
    image::imageops::resize(img, n, n, image::imageops::FilterType::Triangle)
}

/// Bilinear rotation about the center into a same-sized image.
fn rotate(src: &RgbaImage, angle: f32) -> RgbaImage {
    let n = src.width();
    let c = n as f32 / 2.0;
    let (sin, cos) = angle.sin_cos();
    let raw = src.as_raw();
    let sample = |x: i32, y: i32, ch: usize| -> f32 {
        if x < 0 || y < 0 || x >= n as i32 || y >= n as i32 {
            0.0
        } else {
            raw[((y as u32 * n + x as u32) * 4) as usize + ch] as f32
        }
    };
    RgbaImage::from_fn(n, n, |x, y| {
        let dx = x as f32 + 0.5 - c;
        let dy = y as f32 + 0.5 - c;
        let sx = cos * dx + sin * dy + c - 0.5;
        let sy = -sin * dx + cos * dy + c - 0.5;
        let (x0, y0) = (sx.floor() as i32, sy.floor() as i32);
        let (fx, fy) = (sx - x0 as f32, sy - y0 as f32);
        let mut out = [0u8; 4];
        for (ch, o) in out.iter_mut().enumerate() {
            let v = sample(x0, y0, ch) * (1.0 - fx) * (1.0 - fy)
                + sample(x0 + 1, y0, ch) * fx * (1.0 - fy)
                + sample(x0, y0 + 1, ch) * (1.0 - fx) * fy
                + sample(x0 + 1, y0 + 1, ch) * fx * fy;
            *o = v.round() as u8;
        }
        image::Rgba(out)
    })
}
