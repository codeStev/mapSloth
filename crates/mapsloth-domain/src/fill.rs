//! Floor fills: polygons on a raster layer covered with a tiled texture.

use crate::{
    color::Color,
    geometry::{Point, Rect, polygon_contains},
    id::{FillId, LayerId},
    opaque::Opaque,
    scene::ContentHash,
};

/// An area of the map covered with a repeating texture (floors, ground).
#[derive(Debug, Clone, PartialEq)]
pub struct Fill {
    /// Stable id.
    pub id: FillId,
    /// Raster layer it lives on.
    pub layer: LayerId,
    /// Outline in grid units, at least three points, closed implicitly.
    pub polygon: Vec<Point>,
    /// The tiled texture's content hash.
    pub texture: ContentHash,
    /// Texture scale: 1.0 repeats the texture at its native size.
    pub scale: f64,
    /// How far the texture is turned, in degrees clockwise (the outline
    /// stays), e.g. roof tiles along their ridge.
    pub rotation: f64,
    /// How much darker the texture is drawn: 0.0 as it is, 1.0 black. Unlike
    /// `tint` it keeps the texture's colours (a roof side in the shade).
    pub shade: f64,
    /// Color multiplied onto the texture.
    pub tint: Option<Color>,
    /// File content not modeled by the domain (e.g. `holes`).
    pub opaque: Opaque,
}

impl Fill {
    /// Whether `p` lies inside the outline (even-odd rule).
    pub fn contains(&self, p: Point) -> bool {
        polygon_contains(&self.polygon, p)
    }

    /// Axis-aligned bounding box of the outline (`None` without points).
    pub fn bounds(&self) -> Option<Rect> {
        let first = *self.polygon.first()?;
        Some(
            self.polygon
                .iter()
                .fold(Rect::spanning(first, first), |r, p| Rect {
                    min: Point::new(r.min.x.min(p.x), r.min.y.min(p.y)),
                    max: Point::new(r.max.x.max(p.x), r.max.y.max(p.y)),
                }),
        )
    }
}

/// The four corners of `rect`, clockwise from the top-left.
pub fn rectangle(rect: Rect) -> Vec<Point> {
    vec![
        rect.min,
        Point::new(rect.max.x, rect.min.y),
        rect.max,
        Point::new(rect.min.x, rect.max.y),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fill(polygon: Vec<Point>) -> Fill {
        Fill {
            id: FillId(1),
            layer: LayerId(1),
            polygon,
            texture: ContentHash::parse(&format!("sha256-{}", "a".repeat(64))).unwrap(),
            scale: 1.0,
            rotation: 0.0,
            shade: 0.0,
            tint: None,
            opaque: Opaque::default(),
        }
    }

    #[test]
    fn contains_follows_a_concave_outline() {
        // An L shape: the notch at the top right is outside.
        let l = fill(vec![
            Point::new(0.0, 0.0),
            Point::new(2.0, 0.0),
            Point::new(2.0, 2.0),
            Point::new(4.0, 2.0),
            Point::new(4.0, 4.0),
            Point::new(0.0, 4.0),
        ]);
        assert!(l.contains(Point::new(1.0, 1.0)));
        assert!(l.contains(Point::new(3.0, 3.0)));
        assert!(!l.contains(Point::new(3.0, 1.0)));
        assert!(!l.contains(Point::new(5.0, 3.0)));
    }

    #[test]
    fn rectangle_bounds_round_trip() {
        let r = Rect::spanning(Point::new(1.0, 2.0), Point::new(3.0, 5.0));
        assert_eq!(fill(rectangle(r)).bounds(), Some(r));
    }
}
