//! Limits on values that come from outside: typed into fields, sent by
//! services (MCP) or read from files. The editor's tools and the services
//! share them, so both accept the same values; anything beyond them is
//! refused before it reaches the map (huge values made screenshots,
//! strokes and maps that couldn't be saved fail).

use std::fmt;

use mapsloth_domain::{
    command::MAX_MAP_CELLS,
    geometry::{Point, Rect},
};

/// How far from the map's origin anything may be, in cells (ten map
/// sides: room to keep things outside a map that was made smaller).
pub const MAX_COORD: f64 = 10.0 * MAX_MAP_CELLS;
/// Largest light radius (bright or dim), in cells.
pub const MAX_LIGHT_RADIUS: f64 = 400.0;
/// Widest path, in cells.
pub const MAX_PATH_WIDTH: f64 = 40.0;
/// Thickest wall, in cells.
pub const MAX_WALL_THICKNESS: f64 = 4.0;
/// Widest door, in cells.
pub const MAX_DOOR_WIDTH: f64 = 40.0;
/// Smallest and largest object scale.
pub const OBJECT_SCALE: (f64, f64) = (0.01, 100.0);
/// Smallest and largest texture scale of floors.
pub const TEXTURE_SCALE: (f64, f64) = (0.01, 100.0);
/// Smallest and largest radius of a brush for the ground, in cells.
pub const BRUSH_RADIUS: (f64, f64) = (0.25, 16.0);
/// Deepest liquid, in the map's unit.
pub const MAX_DEPTH: f64 = 100_000.0;
/// Most points one stroke or outline may have.
pub const MAX_POINTS: usize = 10_000;

/// A value outside its limits.
#[derive(Debug, Clone, PartialEq)]
pub struct OutOfRange {
    /// What the value is, e.g. `light radius`.
    pub what: &'static str,
    /// Lowest allowed value.
    pub min: f64,
    /// Highest allowed value.
    pub max: f64,
}

impl fmt::Display for OutOfRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} must be {} to {}", self.what, self.min, self.max)
    }
}

impl std::error::Error for OutOfRange {}

/// `value` if it is a number from `min` to `max`.
pub fn within(what: &'static str, value: f64, min: f64, max: f64) -> Result<f64, OutOfRange> {
    if value.is_finite() && (min..=max).contains(&value) {
        Ok(value)
    } else {
        Err(OutOfRange { what, min, max })
    }
}

/// `p` if both coordinates are within [`MAX_COORD`] of the origin.
pub fn point(p: Point) -> Result<Point, OutOfRange> {
    within("coordinates", p.x, -MAX_COORD, MAX_COORD)?;
    within("coordinates", p.y, -MAX_COORD, MAX_COORD)?;
    Ok(p)
}

/// `points` if there are at most [`MAX_POINTS`] and each passes [`point`].
pub fn points(points: Vec<Point>) -> Result<Vec<Point>, OutOfRange> {
    if points.len() > MAX_POINTS {
        return Err(OutOfRange {
            what: "the number of points",
            min: 0.0,
            max: MAX_POINTS as f64,
        });
    }
    for p in &points {
        point(*p)?;
    }
    Ok(points)
}

/// `r` if both corners pass [`point`].
pub fn rect(r: Rect) -> Result<Rect, OutOfRange> {
    point(r.min)?;
    point(r.max)?;
    Ok(r)
}

/// A light's beam width in degrees, if 1 to 360 (360 = all around).
pub fn light_beam(value: f64) -> Result<f64, OutOfRange> {
    within("a light's beam", value, 1.0, 360.0)
}

/// A light's bright and dim radius, if both are 0 to [`MAX_LIGHT_RADIUS`].
pub fn light_radius(value: f64) -> Result<f64, OutOfRange> {
    within("a light radius", value, 0.0, MAX_LIGHT_RADIUS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_beyond_the_limits_are_refused() {
        assert_eq!(within("x", 2.0, 0.0, 4.0), Ok(2.0));
        for bad in [f64::NAN, f64::INFINITY, -1.0, 5.0] {
            assert!(within("x", bad, 0.0, 4.0).is_err(), "{bad}");
        }
        assert!(point(Point::new(1.0, -MAX_COORD)).is_ok());
        assert!(point(Point::new(1e9, 0.0)).is_err());
        assert!(points(vec![Point::new(0.0, 0.0); MAX_POINTS + 1]).is_err());
        assert_eq!(
            light_radius(1e308).unwrap_err().to_string(),
            "a light radius must be 0 to 400"
        );
    }
}
