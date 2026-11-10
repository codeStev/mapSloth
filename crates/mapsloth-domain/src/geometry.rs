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

    /// Size in grid units of an object with `base` size under this transform.
    pub fn size(&self, base: Point) -> Point {
        Point::new(base.x * self.scale.x.abs(), base.y * self.scale.y.abs())
    }

    /// Whether `p` lies inside the rotated rectangle of an object with
    /// `base` size placed with this transform.
    pub fn contains(&self, base: Point, p: Point) -> bool {
        let size = self.size(base);
        let local = rotate(
            Point::new(p.x - self.position.x, p.y - self.position.y),
            -self.rotation,
        );
        local.x.abs() <= size.x / 2.0 && local.y.abs() <= size.y / 2.0
    }

    /// Corners of the rotated rectangle (top-left, top-right, bottom-right,
    /// bottom-left before rotation).
    pub fn corners(&self, base: Point) -> [Point; 4] {
        let h = self.size(base);
        let (hx, hy) = (h.x / 2.0, h.y / 2.0);
        [(-hx, -hy), (hx, -hy), (hx, hy), (-hx, hy)].map(|(x, y)| {
            let r = rotate(Point::new(x, y), self.rotation);
            Point::new(self.position.x + r.x, self.position.y + r.y)
        })
    }
}

/// `p` rotated clockwise (y grows downwards) by `degrees` around the origin.
pub fn rotate(p: Point, degrees: f64) -> Point {
    let (sin, cos) = degrees.to_radians().sin_cos();
    Point::new(p.x * cos - p.y * sin, p.x * sin + p.y * cos)
}

/// Axis-aligned rectangle in grid units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// Smallest x and y.
    pub min: Point,
    /// Largest x and y.
    pub max: Point,
}

impl Rect {
    /// The rectangle spanned by two corner points in any order.
    pub fn spanning(a: Point, b: Point) -> Self {
        Self {
            min: Point::new(a.x.min(b.x), a.y.min(b.y)),
            max: Point::new(a.x.max(b.x), a.y.max(b.y)),
        }
    }

    /// Whether `p` lies inside (inclusive).
    pub fn contains(&self, p: Point) -> bool {
        (self.min.x..=self.max.x).contains(&p.x) && (self.min.y..=self.max.y).contains(&p.y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contains_respects_rotation_and_scale() {
        let mut t = Transform::at(Point::new(5.0, 5.0));
        t.scale = Point::new(4.0, 1.0);
        let base = Point::new(1.0, 1.0);
        assert!(t.contains(base, Point::new(6.9, 5.0)));
        assert!(!t.contains(base, Point::new(5.0, 6.9)));
        t.rotation = 90.0;
        assert!(!t.contains(base, Point::new(6.9, 5.0)));
        assert!(t.contains(base, Point::new(5.0, 6.9)));
    }

    #[test]
    fn corners_of_rotated_square() {
        let mut t = Transform::at(Point::new(0.0, 0.0));
        t.rotation = 90.0;
        let c = t.corners(Point::new(2.0, 2.0));
        assert!(
            (c[0].x - 1.0).abs() < 1e-9 && (c[0].y + 1.0).abs() < 1e-9,
            "{c:?}"
        );
    }

    #[test]
    fn rect_spanning_any_order() {
        let r = Rect::spanning(Point::new(3.0, 1.0), Point::new(1.0, 4.0));
        assert_eq!(r.min, Point::new(1.0, 1.0));
        assert!(r.contains(Point::new(2.0, 2.0)));
        assert!(!r.contains(Point::new(0.5, 2.0)));
    }
}
