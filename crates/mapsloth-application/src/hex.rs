//! Hex grid geometry. One grid unit is the distance between opposite flat
//! sides. Rows (`HexRow`) have pointy tops, odd rows shifted half a hex to
//! the right; columns (`HexColumn`) are the same turned by 90° (odd
//! columns shifted down). The renderer's grid lines use the same lattice.

use mapsloth_domain::{geometry::Point, scene::GridKind};

const SQRT3: f64 = 1.732_050_807_568_877_2;
/// Distance between row centers (rows) or column centers (columns).
pub const ROW_STEP: f64 = SQRT3 / 2.0;
/// Center to corner.
pub const CIRCUMRADIUS: f64 = 1.0 / SQRT3;

/// Swaps x and y for columns, so all math can be done in row form.
fn to_rows(kind: GridKind, p: Point) -> Point {
    if kind == GridKind::HexColumn {
        Point::new(p.y, p.x)
    } else {
        p
    }
}

/// The center of the hex containing `p` (rows or columns).
pub fn nearest_center(kind: GridKind, p: Point) -> Point {
    let q = to_rows(kind, p);
    // Two rectangular lattices of centers; the nearer candidate wins.
    let (sx, sy) = (1.0, SQRT3);
    let base = Point::new(0.5, ROW_STEP);
    let candidate = |offset: Point| {
        let (ox, oy) = (base.x + offset.x, base.y + offset.y);
        let i = ((q.x - ox) / sx).round();
        let j = ((q.y - oy) / sy).round();
        Point::new(ox + i * sx, oy + j * sy)
    };
    let a = candidate(Point::new(0.0, 0.0));
    let b = candidate(Point::new(0.5, ROW_STEP));
    let d = |c: Point| (c.x - q.x).hypot(c.y - q.y);
    to_rows(kind, if d(a) <= d(b) { a } else { b })
}

/// The six corners of the hex centered at `center`.
pub fn corners(kind: GridKind, center: Point) -> [Point; 6] {
    let c = to_rows(kind, center);
    std::array::from_fn(|k| {
        // Pointy top: corners at 30° + 60° steps, starting at the top.
        let angle = (-90.0 + 60.0 * k as f64).to_radians();
        let corner = Point::new(
            c.x + CIRCUMRADIUS * angle.cos(),
            c.y + CIRCUMRADIUS * angle.sin(),
        );
        to_rows(kind, corner)
    })
}

/// The nearest hex center or corner to `p`.
pub fn nearest_center_or_corner(kind: GridKind, p: Point) -> Point {
    let center = nearest_center(kind, p);
    let d = |c: Point| (c.x - p.x).hypot(c.y - p.y);
    corners(kind, center)
        .into_iter()
        .fold(center, |best, c| if d(c) < d(best) { c } else { best })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Point, b: Point) -> bool {
        (a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9
    }

    #[test]
    fn row_centers_alternate_by_half_a_hex() {
        let k = GridKind::HexRow;
        assert!(close(
            nearest_center(k, Point::new(0.6, 0.9)),
            Point::new(0.5, ROW_STEP)
        ));
        let second_row = nearest_center(k, Point::new(1.0, 2.0 * ROW_STEP));
        assert!(
            close(second_row, Point::new(1.0, 2.0 * ROW_STEP)),
            "{second_row:?}"
        );
    }

    #[test]
    fn neighbors_are_one_unit_apart_and_corners_on_the_circumcircle() {
        for k in [GridKind::HexRow, GridKind::HexColumn] {
            let c = nearest_center(k, Point::new(5.2, 5.1));
            for corner in corners(k, c) {
                let r = (corner.x - c.x).hypot(corner.y - c.y);
                assert!((r - CIRCUMRADIUS).abs() < 1e-9);
            }
            // The neighbor across a flat side is exactly 1 away.
            let side = if k == GridKind::HexRow {
                Point::new(c.x + 1.0, c.y)
            } else {
                Point::new(c.x, c.y + 1.0)
            };
            assert!(close(nearest_center(k, side), side));
        }
    }

    #[test]
    fn corners_win_when_closer_than_the_center() {
        let k = GridKind::HexRow;
        let c = nearest_center(k, Point::new(3.0, 3.0));
        let top = corners(k, c)[0];
        let near_top = Point::new(top.x + 0.02, top.y + 0.02);
        assert!(close(nearest_center_or_corner(k, near_top), top));
    }
}
