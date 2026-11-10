//! Geometry in grid units (cells). Pixels never appear in the domain (ADR-0002).

/// A point or vector in grid units.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    /// Horizontal position, growing to the right.
    pub x: f64,
    /// Vertical position, growing downwards.
    pub y: f64,
}

impl Point {
    /// Creates a point.
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

/// Position, rotation, scale and mirroring of a placed object.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    /// Center of the object, in grid units.
    pub position: Point,
    /// Clockwise rotation in degrees.
    pub rotation: f64,
    /// Scale factors (1.0 = the asset's native size).
    pub scale: Point,
    /// Mirrored horizontally.
    pub mirror: bool,
}

impl Transform {
    /// Unrotated, unscaled, unmirrored at `position`.
    pub const fn at(position: Point) -> Self {
        Self {
            position,
            rotation: 0.0,
            scale: Point::new(1.0, 1.0),
            mirror: false,
        }
    }
}
