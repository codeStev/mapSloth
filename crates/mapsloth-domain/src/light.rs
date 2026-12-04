//! Light sources: bright and dim radius, color, on or off, all around or
//! in a beam.

use crate::{
    color::Color,
    geometry::Point,
    id::{LevelId, LightId},
    opaque::Opaque,
};

/// A beam this wide (degrees) shines all around.
pub const FULL_CIRCLE: f64 = 360.0;

/// A light source.
#[derive(Debug, Clone, PartialEq)]
pub struct Light {
    /// Stable id.
    pub id: LightId,
    /// Center in grid units.
    pub position: Point,
    /// Radius of bright light, in grid units.
    pub bright: f64,
    /// Radius of dim light (≥ bright), in grid units.
    pub dim: f64,
    /// Light color.
    pub color: Color,
    /// 0.0 to 1.0.
    pub intensity: f64,
    /// Whether it's on.
    pub on: bool,
    /// Width of its beam in degrees, 360 = all around (ADR-0067).
    pub angle: f64,
    /// Where the beam points, in degrees clockwise from straight down (as
    /// Foundry turns lights); meaningless when it shines all around.
    pub rotation: f64,
    /// Levels it is on (empty = every level).
    pub levels: Vec<LevelId>,
    /// File content not modeled by the domain (animation, elevation, …).
    pub opaque: Opaque,
}

impl Light {
    /// Whether it shines in one direction only (a beam narrower than all around).
    pub fn directional(&self) -> bool {
        self.angle < FULL_CIRCLE
    }

    /// The direction its beam's middle points to, as an angle in radians
    /// from the +x axis (y down, like the map).
    pub fn heading(&self) -> f64 {
        (self.rotation + 90.0).to_radians()
    }

    /// A warm torch-like light at `position`: bright 4, dim 8 cells (20 ft / 40 ft on a 5 ft grid).
    pub fn torch(id: LightId, position: Point) -> Self {
        Self {
            id,
            position,
            bright: 4.0,
            dim: 8.0,
            color: Color::rgb(0xff, 0xb0, 0x60),
            intensity: 0.8,
            on: true,
            angle: FULL_CIRCLE,
            rotation: 0.0,
            levels: Vec::new(),
            opaque: Opaque::default(),
        }
    }
}
