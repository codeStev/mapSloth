//! Paths: textured strips along a smoothed line (roads, trails, rivers'
//! banks, cracks). The texture runs along the path and repeats.

use crate::{
    geometry::Point,
    id::{LayerId, PathId},
    opaque::Opaque,
    scene::ContentHash,
};

/// A path.
#[derive(Debug, Clone, PartialEq)]
pub struct Path {
    /// Stable id.
    pub id: PathId,
    /// The layer it is on (ADR-0123); `None`: the ground, above the
    /// leading Floor layers.
    pub layer: Option<LayerId>,
    /// Control points in grid units (at least two).
    pub points: Vec<Point>,
    /// Width in grid units.
    pub width: f64,
    /// Texture repeated along the path (its x axis runs along it).
    pub texture: ContentHash,
    /// Closed loop (last point connects to the first).
    pub closed: bool,
    /// Smooth curve through the points instead of straight segments.
    pub smooth: bool,
    /// Width of the soft edges as a fraction of the half width (0..=1).
    pub fade: f64,
    /// File content not modeled by the domain.
    pub opaque: Opaque,
}
