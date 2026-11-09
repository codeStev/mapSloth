//! Per-phase frame statistics, printed as a table at the end of the benchmark.

use crate::textures::TextureCache;

#[derive(Default)]
struct PhaseStats {
    interval_ms: Vec<f32>,
    paint_ms: Vec<f32>,
    breakdown: [Vec<f32>; 4],
    visible: Vec<usize>,
    misses: u64,
    gen_ms: f32,
}

pub struct Stats {
    names: Vec<&'static str>,
    phases: Vec<PhaseStats>,
}

impl Stats {
    pub fn new(names: Vec<&'static str>) -> Self {
        let phases = names.iter().map(|_| PhaseStats::default()).collect();
        Self { names, phases }
    }

    pub fn record(
        &mut self,
        phase: usize,
        interval_ms: f32,
        paint_ms: f32,
        breakdown: [f32; 4],
        visible: usize,
        misses: u32,
        gen_ms: f32,
    ) {
        let p = &mut self.phases[phase];
        p.interval_ms.push(interval_ms);
        p.paint_ms.push(paint_ms);
        for (v, b) in p.breakdown.iter_mut().zip(breakdown) {
            v.push(b);
        }
        p.visible.push(visible);
        p.misses += misses as u64;
        p.gen_ms += gen_ms;
    }

    pub fn report(&self, textures: &TextureCache) {
        println!();
        println!("=== render spike results ===");
        for (name, p) in self.names.iter().zip(&self.phases) {
            if p.interval_ms.is_empty() {
                println!("{name}: no samples");
                continue;
            }
            let fps = 1000.0 / mean(&p.interval_ms);
            let vis = p.visible.iter().sum::<usize>() / p.visible.len();
            println!("{name}");
            println!(
                "  frames {:>5} | avg fps {:>6.1} | visible sprites avg {vis}",
                p.interval_ms.len(),
                fps
            );
            println!(
                "  frame interval ms  p50 {:>6.2}  p95 {:>6.2}  p99 {:>6.2}  max {:>6.2}",
                pct(&p.interval_ms, 0.50),
                pct(&p.interval_ms, 0.95),
                pct(&p.interval_ms, 0.99),
                pct(&p.interval_ms, 1.0)
            );
            println!(
                "  cpu paint ms       p50 {:>6.2}  p95 {:>6.2}  p99 {:>6.2}  max {:>6.2}",
                pct(&p.paint_ms, 0.50),
                pct(&p.paint_ms, 0.95),
                pct(&p.paint_ms, 0.99),
                pct(&p.paint_ms, 1.0)
            );
            println!(
                "  paint p50 breakdown ms: cull {:.2} | sprites {:.2} | walls {:.2} | lights {:.2}",
                pct(&p.breakdown[0], 0.5),
                pct(&p.breakdown[1], 0.5),
                pct(&p.breakdown[2], 0.5),
                pct(&p.breakdown[3], 0.5)
            );
            println!(
                "  rotation fallbacks {} | rotation gen total {:.0} ms",
                p.misses, p.gen_ms
            );
        }
        println!(
            "rotated cache: {} imgs, {} MB, generated {}, evicted {}",
            textures.cached_count(),
            textures.cached_bytes() / (1024 * 1024),
            textures.total_generated,
            textures.total_evicted
        );
    }
}

fn mean(v: &[f32]) -> f32 {
    v.iter().sum::<f32>() / v.len() as f32
}

fn pct(v: &[f32], q: f32) -> f32 {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.total_cmp(b));
    s[((s.len() - 1) as f32 * q).round() as usize]
}
