//! Light sources: bright and dim radius, color, on or off.

use crate::{
    color::Color,
    geometry::Point,
    id::{LevelId, LightId},
    opaque::Opaque,
};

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
    /// Levels it is on (empty = every level).
    pub levels: Vec<LevelId>,
    /// File content not modeled by the domain (angle, rotation, animation, elevation, …).
    pub opaque: Opaque,
}

impl Light {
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
            levels: Vec::new(),
            opaque: Opaque::default(),
        }
    }
}
