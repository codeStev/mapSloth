//! The view onto the map: pan, zoom and screen ↔ world conversion. Screen
//! coordinates are logical pixels relative to the viewport's top-left corner.

use mapsloth_domain::geometry::Point;

/// Smallest and largest zoom, in logical pixels per grid cell.
pub const ZOOM_RANGE: (f64, f64) = (4.0, 400.0);

/// Where the viewport looks and how far it's zoomed in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    /// World point (grid units) at the viewport's center.
    pub center: Point,
    /// Logical pixels per grid cell.
    pub zoom: f64,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            center: Point::default(),
            zoom: 32.0,
        }
    }
}

impl Camera {
    /// World position shown at screen position `p` in a viewport of `size`.
    pub fn screen_to_world(&self, p: Point, size: Point) -> Point {
        Point::new(
            self.center.x + (p.x - size.x / 2.0) / self.zoom,
            self.center.y + (p.y - size.y / 2.0) / self.zoom,
        )
    }

    /// Screen position of world position `p` in a viewport of `size`.
    pub fn world_to_screen(&self, p: Point, size: Point) -> Point {
        Point::new(
            size.x / 2.0 + (p.x - self.center.x) * self.zoom,
            size.y / 2.0 + (p.y - self.center.y) * self.zoom,
        )
    }

    /// Moves the view so the map follows a drag of `(dx, dy)` screen pixels.
    pub fn pan_by(&mut self, dx: f64, dy: f64) {
        self.center.x -= dx / self.zoom;
        self.center.y -= dy / self.zoom;
    }

    /// Zooms by `factor`, keeping the world point under `cursor` in place.
    pub fn zoom_at(&mut self, cursor: Point, size: Point, factor: f64) {
        let before = self.screen_to_world(cursor, size);
        self.zoom = (self.zoom * factor).clamp(ZOOM_RANGE.0, ZOOM_RANGE.1);
        let after = self.screen_to_world(cursor, size);
        self.center.x += before.x - after.x;
        self.center.y += before.y - after.y;
    }

    /// Centers a map of `map_size` grid units in a viewport of `size`,
    /// zoomed so it fits with a small margin.
    pub fn fit(map_size: Point, size: Point) -> Self {
        let zoom = (size.x / map_size.x).min(size.y / map_size.y) * 0.9;
        Self {
            center: Point::new(map_size.x / 2.0, map_size.y / 2.0),
            zoom: zoom.clamp(ZOOM_RANGE.0, ZOOM_RANGE.1),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: Point = Point::new(800.0, 600.0);

    fn close(a: Point, b: Point) -> bool {
        (a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9
    }

    #[test]
    fn screen_and_world_are_inverse() {
        let cam = Camera {
            center: Point::new(12.5, 7.0),
            zoom: 37.0,
        };
        for p in [
            Point::new(0.0, 0.0),
            Point::new(799.0, 1.0),
            Point::new(400.0, 300.0),
        ] {
            assert!(close(
                cam.world_to_screen(cam.screen_to_world(p, VIEW), VIEW),
                p
            ));
        }
        assert!(close(
            cam.screen_to_world(Point::new(400.0, 300.0), VIEW),
            cam.center
        ));
    }

    #[test]
    fn zoom_keeps_the_point_under_the_cursor() {
        let mut cam = Camera {
            center: Point::new(10.0, 10.0),
            zoom: 20.0,
        };
        let cursor = Point::new(120.0, 450.0);
        let before = cam.screen_to_world(cursor, VIEW);
        cam.zoom_at(cursor, VIEW, 1.7);
        assert!(close(cam.screen_to_world(cursor, VIEW), before));
        assert_eq!(cam.zoom, 34.0);
    }

    #[test]
    fn zoom_is_clamped() {
        let mut cam = Camera::default();
        cam.zoom_at(Point::new(0.0, 0.0), VIEW, 1000.0);
        assert_eq!(cam.zoom, ZOOM_RANGE.1);
        cam.zoom_at(Point::new(0.0, 0.0), VIEW, 1e-6);
        assert_eq!(cam.zoom, ZOOM_RANGE.0);
    }

    #[test]
    fn pan_follows_the_drag() {
        let mut cam = Camera {
            center: Point::new(5.0, 5.0),
            zoom: 10.0,
        };
        let grabbed = cam.screen_to_world(Point::new(100.0, 100.0), VIEW);
        cam.pan_by(30.0, -20.0);
        assert!(close(
            cam.screen_to_world(Point::new(130.0, 80.0), VIEW),
            grabbed
        ));
    }

    #[test]
    fn fit_shows_the_whole_map() {
        let cam = Camera::fit(Point::new(40.0, 30.0), VIEW);
        assert!(close(cam.center, Point::new(20.0, 15.0)));
        let top_left = cam.world_to_screen(Point::new(0.0, 0.0), VIEW);
        let bottom_right = cam.world_to_screen(Point::new(40.0, 30.0), VIEW);
        assert!(top_left.x >= 0.0 && top_left.y >= 0.0);
        assert!(bottom_right.x <= VIEW.x && bottom_right.y <= VIEW.y);
    }
}
