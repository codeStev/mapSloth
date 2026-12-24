//! Fluids: areas of water, lava, swamp, acid or custom liquids, as
//! polygons with holes plus their gameplay meaning (spec `fluids`).

use crate::{
    geometry::Point,
    id::{FluidId, LayerId},
    opaque::Opaque,
};

/// What kind of liquid.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum FluidKind {
    /// Water.
    Water,
    /// Lava.
    Lava,
    /// Swamp or bog.
    Swamp,
    /// Acid.
    Acid,
    /// Anything else, by name (drawn like water).
    Custom(String),
}

impl FluidKind {
    /// The built-in kinds, in menu order.
    pub const BUILT_IN: [FluidKind; 4] = [Self::Water, Self::Lava, Self::Swamp, Self::Acid];

    /// Gameplay tags a new area of this kind gets.
    pub fn default_gameplay(&self) -> Vec<String> {
        match self {
            Self::Water => vec!["swim".into()],
            Self::Swamp => vec!["difficult-terrain".into()],
            Self::Lava | Self::Acid => vec!["difficult-terrain".into(), "damage".into()],
            Self::Custom(_) => Vec::new(),
        }
    }
}

/// Flow of a fluid.
#[derive(Debug, Clone, PartialEq)]
pub struct Flow {
    /// Direction (not necessarily normalized).
    pub direction: Point,
    /// Speed in grid units per second.
    pub speed: f64,
    /// File content not modeled by the domain.
    pub opaque: Opaque,
}

/// One connected area of fluid.
#[derive(Debug, Clone, PartialEq)]
pub struct Fluid {
    /// Stable id.
    pub id: FluidId,
    /// The layer it is on (ADR-0123); `None`: the ground, above the
    /// leading Floor layers.
    pub layer: Option<LayerId>,
    /// Kind of liquid.
    pub kind: FluidKind,
    /// Outline in grid units, closed implicitly.
    pub polygon: Vec<Point>,
    /// Islands inside the outline.
    pub holes: Vec<Vec<Point>>,
    /// Depth in the grid's real-world unit.
    pub depth: f64,
    /// Flow, if it moves.
    pub flow: Option<Flow>,
    /// Gameplay tags, e.g. `swim`, `difficult-terrain`.
    pub gameplay: Vec<String>,
    /// File content not modeled by the domain (style, level, …).
    pub opaque: Opaque,
}

/// Whether `p` lies inside `ring` (even-odd rule).
pub fn ring_contains(ring: &[Point], p: Point) -> bool {
    let mut inside = false;
    let n = ring.len();
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + n - 1) % n]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
    }
    inside
}

impl Fluid {
    /// Whether `p` is covered: inside the outline and outside every hole.
    pub fn contains(&self, p: Point) -> bool {
        ring_contains(&self.polygon, p) && !self.holes.iter().any(|h| ring_contains(h, p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x0: f64, y0: f64, s: f64) -> Vec<Point> {
        vec![
            Point::new(x0, y0),
            Point::new(x0 + s, y0),
            Point::new(x0 + s, y0 + s),
            Point::new(x0, y0 + s),
        ]
    }

    #[test]
    fn holes_are_not_covered() {
        let pond = Fluid {
            id: FluidId(1),
            layer: None,
            kind: FluidKind::Water,
            polygon: square(0.0, 0.0, 10.0),
            holes: vec![square(4.0, 4.0, 2.0)],
            depth: 1.5,
            flow: None,
            gameplay: FluidKind::Water.default_gameplay(),
            opaque: Opaque::default(),
        };
        assert!(pond.contains(Point::new(1.0, 1.0)));
        assert!(!pond.contains(Point::new(5.0, 5.0)), "island");
        assert!(!pond.contains(Point::new(11.0, 5.0)));
    }
}
