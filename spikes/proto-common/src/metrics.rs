//! Scripted UI benchmark (`AUTO=1`) and its report.

use std::time::Instant;

/// What the UI should do during a phase.
#[derive(Clone, Copy, Debug)]
pub struct Action {
    /// Asset grid scroll speed in logical px per second (0 = still).
    pub grid_scroll: f32,
    /// Pan the map continuously.
    pub pan_map: bool,
    /// Search query to apply at phase start (None = keep).
    pub search: Option<&'static str>,
}

pub struct Phase {
    pub name: &'static str,
    pub secs: f32,
    pub action: Action,
}

pub const PHASES: &[Phase] = &[
    Phase { name: "idle", secs: 3.0, action: Action { grid_scroll: 0.0, pan_map: false, search: None } },
    Phase { name: "scroll asset grid (3000 px/s)", secs: 6.0, action: Action { grid_scroll: 3000.0, pan_map: false, search: None } },
    Phase { name: "scroll grid + pan map", secs: 6.0, action: Action { grid_scroll: 3000.0, pan_map: true, search: None } },
    Phase { name: "search 'tree' + scroll", secs: 5.0, action: Action { grid_scroll: 1500.0, pan_map: false, search: Some("tree") } },
];

#[derive(Default)]
struct Samples {
    interval_ms: Vec<f32>,
}

pub struct Recorder {
    toolkit: &'static str,
    pub enabled: bool,
    process_start: Instant,
    started: Option<Instant>,
    last_frame: Option<Instant>,
    first_frame_ms: Option<f32>,
    phases: Vec<Samples>,
    thumb_latency_ms: Vec<f32>,
    rss_peak_mb: f32,
    last_rss: Instant,
    current: usize,
    reported: bool,
    pub fps: f32,
}

pub enum Step {
    /// Keep going; apply this action. `entered` is true on the first frame of a phase.
    Run { action: Action, entered: bool, elapsed_in_phase: f32 },
    /// Script finished, report printed; quit.
    Done,
    /// Not in AUTO mode.
    Manual,
}

impl Recorder {
    pub fn new(toolkit: &'static str, process_start: Instant) -> Self {
        Self {
            toolkit,
            enabled: bench_common::env("AUTO", 0) == 1,
            process_start,
            started: None,
            last_frame: None,
            first_frame_ms: None,
            phases: PHASES.iter().map(|_| Samples::default()).collect(),
            thumb_latency_ms: Vec::new(),
            rss_peak_mb: 0.0,
            last_rss: Instant::now(),
            current: usize::MAX,
            reported: false,
            fps: 0.0,
        }
    }

    /// Call once per presented frame.
    pub fn frame(&mut self) -> Step {
        let now = Instant::now();
        self.first_frame_ms.get_or_insert((now - self.process_start).as_secs_f32() * 1000.0);
        let interval = self.last_frame.map(|t| (now - t).as_secs_f32() * 1000.0);
        self.last_frame = Some(now);
        if let Some(ms) = interval {
            self.fps = self.fps * 0.9 + 1000.0 / ms.max(0.01) * 0.1;
        }
        if now - self.last_rss > std::time::Duration::from_millis(250) {
            self.last_rss = now;
            self.rss_peak_mb = self.rss_peak_mb.max(rss_mb().unwrap_or(0.0));
        }
        if !self.enabled {
            return Step::Manual;
        }
        let started = *self.started.get_or_insert(now);
        let mut t = (now - started).as_secs_f32();
        for (i, p) in PHASES.iter().enumerate() {
            if t < p.secs {
                let entered = self.current != i;
                self.current = i;
                // First 0.5 s of a phase is warm-up.
                if let (Some(ms), false, true) = (interval, entered, t > 0.5) {
                    self.phases[i].interval_ms.push(ms);
                }
                return Step::Run { action: p.action, entered, elapsed_in_phase: t };
            }
            t -= p.secs;
        }
        if !self.reported {
            self.reported = true;
            self.report();
        }
        Step::Done
    }

    pub fn thumb_latency(&mut self, ms: f32) {
        if self.enabled {
            self.thumb_latency_ms.push(ms);
        }
    }

    fn report(&self) {
        println!();
        println!("=== {} UI prototype ===", self.toolkit);
        println!("first frame after {:.0} ms | peak RSS {:.0} MB", self.first_frame_ms.unwrap_or(0.0), self.rss_peak_mb);
        for (p, s) in PHASES.iter().zip(&self.phases) {
            if s.interval_ms.is_empty() {
                println!("{:34} no samples", p.name);
                continue;
            }
            let mean = s.interval_ms.iter().sum::<f32>() / s.interval_ms.len() as f32;
            println!(
                "{:34} avg fps {:>6.1} | frame ms p50 {:>6.2} p95 {:>6.2} p99 {:>6.2} max {:>6.2}",
                p.name,
                1000.0 / mean,
                pct(&s.interval_ms, 0.5),
                pct(&s.interval_ms, 0.95),
                pct(&s.interval_ms, 0.99),
                pct(&s.interval_ms, 1.0)
            );
        }
        if !self.thumb_latency_ms.is_empty() {
            println!(
                "thumbnails: {} decoded | latency ms p50 {:.0} p95 {:.0} max {:.0}",
                self.thumb_latency_ms.len(),
                pct(&self.thumb_latency_ms, 0.5),
                pct(&self.thumb_latency_ms, 0.95),
                pct(&self.thumb_latency_ms, 1.0)
            );
        }
    }
}

fn pct(v: &[f32], q: f32) -> f32 {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.total_cmp(b));
    s[((s.len() - 1) as f32 * q).round() as usize]
}

/// Resident set size in MB (Linux only).
pub fn rss_mb() -> Option<f32> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let kb: f32 = status.lines().find(|l| l.starts_with("VmRSS:"))?.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb / 1024.0)
}
