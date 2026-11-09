//! Drives the scripted camera and collects per-phase frame statistics.
//!
//! Call [`Driver::tick`] once per frame before drawing, then
//! [`Driver::record_cpu`] with the CPU time spent preparing the frame.

use std::time::Instant;

use crate::{camera::PHASES, env, Camera};

pub enum Tick {
    /// Draw with this camera.
    Draw(Camera),
    /// Benchmark finished; report has been printed. Quit the app.
    Done,
}

#[derive(Default)]
struct PhaseStats {
    interval_ms: Vec<f32>,
    cpu_ms: Vec<f32>,
    visible: Vec<usize>,
}

pub struct Driver {
    framework: &'static str,
    interactive: bool,
    phase_secs: f32,
    started: Option<Instant>,
    last_frame: Option<Instant>,
    current: Option<(usize, bool)>,
    phases: Vec<PhaseStats>,
    camera: Camera,
    reported: bool,
    /// Smoothed fps for an on-screen HUD.
    pub fps: f32,
}

impl Driver {
    pub fn new(framework: &'static str) -> Self {
        Self {
            framework,
            interactive: env("INTERACTIVE", 0) == 1,
            phase_secs: env("PHASE_SECS", 6.0),
            started: None,
            last_frame: None,
            current: None,
            phases: PHASES.iter().map(|_| PhaseStats::default()).collect(),
            camera: (PHASES[0].camera)(0.0),
            reported: false,
            fps: 0.0,
        }
    }

    pub fn interactive(&self) -> bool {
        self.interactive
    }

    /// Mutable camera for interactive pan/zoom.
    pub fn camera_mut(&mut self) -> &mut Camera {
        &mut self.camera
    }

    /// Per-frame driver for frameworks with a frame callback: records the
    /// frame interval and returns the camera for this frame.
    pub fn tick(&mut self) -> Tick {
        let tick = self.advance();
        self.frame_presented(None);
        tick
    }

    /// Advances the scripted camera to "now" without recording a frame.
    /// For retained-mode frameworks: call from a timer, push the camera into
    /// the UI, and call [`Driver::frame_presented`] when a frame is rendered.
    pub fn advance(&mut self) -> Tick {
        let now = Instant::now();
        let started = *self.started.get_or_insert(now);
        if self.interactive {
            return Tick::Draw(self.camera);
        }
        let t = (now - started).as_secs_f32();
        let phase = (t / self.phase_secs) as usize;
        if phase >= PHASES.len() {
            if !self.reported {
                self.report();
                self.reported = true;
            }
            return Tick::Done;
        }
        let local = t - phase as f32 * self.phase_secs;
        // The first second of each phase is warm-up.
        self.current = Some((phase, local > 1.0));
        self.camera = (PHASES[phase].camera)(local);
        Tick::Draw(self.camera)
    }

    /// Records a presented frame (interval since the previous one) and,
    /// optionally, the CPU time it took.
    pub fn frame_presented(&mut self, cpu: Option<(f32, usize)>) {
        let now = Instant::now();
        let interval = self.last_frame.map(|t| (now - t).as_secs_f32() * 1000.0);
        self.last_frame = Some(now);
        if let Some(ms) = interval {
            self.fps = self.fps * 0.9 + 1000.0 / ms.max(0.01) * 0.1;
        }
        if let (Some(ms), Some((phase, true))) = (interval, self.current) {
            self.phases[phase].interval_ms.push(ms);
        }
        if let Some((cpu_ms, visible)) = cpu {
            self.record_cpu(cpu_ms, visible);
        }
    }

    pub fn record_cpu(&mut self, cpu_ms: f32, visible: usize) {
        if let Some((phase, true)) = self.current {
            let p = &mut self.phases[phase];
            p.cpu_ms.push(cpu_ms);
            p.visible.push(visible);
        }
    }

    /// For frameworks that measure frames themselves (e.g. in JavaScript):
    /// add one sample to a phase. Call [`Driver::finish`] afterwards.
    pub fn push_sample(&mut self, phase: usize, interval_ms: f32, cpu_ms: f32, visible: usize) {
        if let Some(p) = self.phases.get_mut(phase) {
            p.interval_ms.push(interval_ms);
            p.cpu_ms.push(cpu_ms);
            p.visible.push(visible);
        }
    }

    pub fn phase_secs(&self) -> f32 {
        self.phase_secs
    }

    /// Prints the report once.
    pub fn finish(&mut self) {
        if !self.reported {
            self.report();
            self.reported = true;
        }
    }

    fn report(&self) {
        println!();
        println!("=== {} results ===", self.framework);
        for (phase, p) in PHASES.iter().zip(&self.phases) {
            println!("{}", phase.name);
            if p.interval_ms.is_empty() {
                println!("  no samples");
                continue;
            }
            let mean = p.interval_ms.iter().sum::<f32>() / p.interval_ms.len() as f32;
            let vis = p.visible.iter().sum::<usize>() / p.visible.len().max(1);
            println!(
                "  frames {:>5} | avg fps {:>6.1} | visible sprites avg {vis}",
                p.interval_ms.len(),
                1000.0 / mean
            );
            println!(
                "  frame interval ms  p50 {:>6.2}  p95 {:>6.2}  p99 {:>6.2}  max {:>6.2}",
                pct(&p.interval_ms, 0.5),
                pct(&p.interval_ms, 0.95),
                pct(&p.interval_ms, 0.99),
                pct(&p.interval_ms, 1.0)
            );
            if !p.cpu_ms.is_empty() {
                println!(
                    "  cpu prepare ms     p50 {:>6.2}  p95 {:>6.2}  p99 {:>6.2}  max {:>6.2}",
                    pct(&p.cpu_ms, 0.5),
                    pct(&p.cpu_ms, 0.95),
                    pct(&p.cpu_ms, 0.99),
                    pct(&p.cpu_ms, 1.0)
                );
            }
        }
    }
}

fn pct(v: &[f32], q: f32) -> f32 {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.total_cmp(b));
    s[((s.len() - 1) as f32 * q).round() as usize]
}
