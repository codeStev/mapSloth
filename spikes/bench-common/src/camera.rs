//! Camera and the scripted benchmark phases (identical to the GPUI spike).

use crate::scene::WORLD;

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    /// World point (grid units) at the viewport center.
    pub center: (f32, f32),
    /// Screen pixels per grid cell.
    pub zoom: f32,
}

impl Camera {
    /// World → viewport-local logical pixels.
    pub fn to_screen(&self, viewport: (f32, f32), x: f32, y: f32) -> (f32, f32) {
        (
            viewport.0 / 2.0 + (x - self.center.0) * self.zoom,
            viewport.1 / 2.0 + (y - self.center.1) * self.zoom,
        )
    }

    /// Visible world rect (min_x, min_y, max_x, max_y).
    pub fn visible(&self, viewport: (f32, f32)) -> (f32, f32, f32, f32) {
        let hw = viewport.0 / 2.0 / self.zoom;
        let hh = viewport.1 / 2.0 / self.zoom;
        (self.center.0 - hw, self.center.1 - hh, self.center.0 + hw, self.center.1 + hh)
    }
}

pub struct Phase {
    pub name: &'static str,
    pub camera: fn(t: f32) -> Camera,
}

pub const PHASES: &[Phase] = &[
    Phase {
        name: "overview (whole map, all sprites visible)",
        camera: |t| Camera {
            center: (WORLD / 2.0 + (t * 0.8).sin() * 4.0, WORLD / 2.0),
            zoom: 4.5,
        },
    },
    Phase {
        name: "mid zoom pan (32 px/cell)",
        camera: |t| Camera {
            center: (
                WORLD / 2.0 + (t * 0.5).cos() * 60.0,
                WORLD / 2.0 + (t * 0.5).sin() * 60.0,
            ),
            zoom: 32.0,
        },
    },
    Phase {
        name: "close zoom pan (128 px/cell)",
        camera: |t| Camera {
            center: (WORLD / 2.0 + (t * 0.4).cos() * 30.0, WORLD / 2.0 + t * 3.0),
            zoom: 128.0,
        },
    },
    Phase {
        name: "zoom sweep (4.5 -> 160 px/cell)",
        camera: |t| Camera {
            center: (WORLD / 2.0, WORLD / 2.0),
            zoom: 4.5 * (35.0f32).powf(0.5 - 0.5 * (t * 1.1).cos()),
        },
    },
];
