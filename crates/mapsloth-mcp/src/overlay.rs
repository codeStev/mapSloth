//! Draws what a baked map leaves out — walls, doors, lights, notes and
//! portals — onto a screenshot, so an assistant can see what it built.

use mapsloth_application::ports::DecodedImage;
use mapsloth_domain::{
    geometry::{Point, Rect},
    portal::Target,
    scene::Scene,
};

const WALL: [u8; 3] = [230, 40, 40];
const DOOR: [u8; 3] = [255, 210, 0];
const NOTE: [u8; 3] = [255, 170, 30];
const PORTAL: [u8; 3] = [40, 220, 230];
/// How much the overlay covers the map under it.
const OPACITY: f64 = 0.6;

/// A map-sized image to draw on at `ppc` pixels per cell: shapes go into
/// a mask first, which is blended over the image once at the end.
struct Canvas<'a> {
    image: &'a mut DecodedImage,
    ppc: f64,
    mask: Vec<Option<[u8; 3]>>,
}

impl Canvas<'_> {
    fn dot(&mut self, x: f64, y: f64, radius: f64, rgb: [u8; 3]) {
        let r = radius.max(0.5);
        let (x0, x1) = ((x - r).floor().max(0.0), (x + r).ceil());
        let (y0, y1) = ((y - r).floor().max(0.0), (y + r).ceil());
        let (w, h) = (f64::from(self.image.width), f64::from(self.image.height));
        let mut py = y0;
        while py <= y1.min(h - 1.0) {
            let mut px = x0;
            while px <= x1.min(w - 1.0) {
                if (px - x).hypot(py - y) <= r {
                    self.mask[(py as u32 * self.image.width + px as u32) as usize] = Some(rgb);
                }
                px += 1.0;
            }
            py += 1.0;
        }
    }

    /// A line between two map points, `width` pixels wide; only the part
    /// on the image is drawn (map files may hold points far outside it).
    fn line(&mut self, a: Point, b: Point, width: f64, rgb: [u8; 3]) {
        let margin = width;
        let bounds = (
            -margin,
            -margin,
            f64::from(self.image.width) + margin,
            f64::from(self.image.height) + margin,
        );
        let a = (a.x * self.ppc, a.y * self.ppc);
        let b = (b.x * self.ppc, b.y * self.ppc);
        let Some(((ax, ay), (bx, by))) = clip(a, b, bounds) else {
            return;
        };
        let steps = (bx - ax).hypot(by - ay).ceil().max(1.0) as usize;
        for i in 0..=steps {
            let t = i as f64 / steps as f64;
            self.dot(ax + (bx - ax) * t, ay + (by - ay) * t, width / 2.0, rgb);
        }
    }

    fn rect(&mut self, r: Rect, width: f64, rgb: [u8; 3]) {
        let corners = [
            r.min,
            Point::new(r.max.x, r.min.y),
            r.max,
            Point::new(r.min.x, r.max.y),
        ];
        for i in 0..4 {
            self.line(corners[i], corners[(i + 1) % 4], width, rgb);
        }
    }

    /// Blends the mask over the image (translucent, so the art under walls
    /// and doors stays visible).
    fn blend(self) {
        let (pixels, _) = self.image.rgba.as_chunks_mut::<4>();
        for (pixel, rgb) in pixels.iter_mut().zip(self.mask) {
            let Some(rgb) = rgb else { continue };
            for (channel, value) in pixel.iter_mut().zip(rgb) {
                *channel = (f64::from(*channel) * (1.0 - OPACITY) + f64::from(value) * OPACITY)
                    .round() as u8;
            }
            pixel[3] = 255;
        }
    }

    fn circle(&mut self, c: Point, radius: f64, width: f64, rgb: [u8; 3]) {
        if !(radius > 0.0 && radius.is_finite() && c.x.is_finite() && c.y.is_finite()) {
            return;
        }
        // One step per pixel of radius is smooth enough; far beyond the
        // image's size more steps add nothing (the lines are clipped).
        let most = f64::from(self.image.width.max(self.image.height)) * 4.0;
        let steps = (radius * self.ppc).ceil().clamp(8.0, most.max(8.0)) as usize * 2;
        let at = |i: usize| {
            let a = i as f64 / steps as f64 * std::f64::consts::TAU;
            Point::new(c.x + radius * a.cos(), c.y + radius * a.sin())
        };
        for i in 0..steps {
            self.line(at(i), at(i + 1), width, rgb);
        }
    }
}

/// The part of the segment `a`–`b` inside `(x0, y0, x1, y1)`
/// (Liang–Barsky), or `None` if none of it is (or it isn't finite).
fn clip(
    a: (f64, f64),
    b: (f64, f64),
    (x0, y0, x1, y1): (f64, f64, f64, f64),
) -> Option<((f64, f64), (f64, f64))> {
    if ![a.0, a.1, b.0, b.1].iter().all(|v| v.is_finite()) {
        return None;
    }
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    for (p, q) in [
        (-dx, a.0 - x0),
        (dx, x1 - a.0),
        (-dy, a.1 - y0),
        (dy, y1 - a.1),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
        }
    }
    (t0 <= t1).then_some((
        (a.0 + dx * t0, a.1 + dy * t0),
        (a.0 + dx * t1, a.1 + dy * t1),
    ))
}

/// Draws the current level's walls, doors, lights, notes and portals onto
/// `image`, a bake of `scene` at `ppc` pixels per cell.
/// `reach`: also circle each light's dim radius (left out when the image is
/// lit, where the light itself shows its reach).
pub fn draw(scene: &Scene, image: &mut DecodedImage, ppc: u32, reach: bool) {
    let ppc = f64::from(ppc);
    let width = (ppc / 10.0).clamp(1.0, 4.0);
    // Walls are hairlines: wall art and doors placed as objects on them
    // (often thinner than a few pixels) stay visible beside the line.
    let hairline = (ppc / 25.0).clamp(1.0, 2.0);
    let pixels = (image.width * image.height) as usize;
    let mut canvas = Canvas {
        image,
        ppc,
        mask: vec![None; pixels],
    };
    for portal in scene.level_portals() {
        canvas.rect(portal.anchor.rect, width, PORTAL);
        if let Target::Here(a) = &portal.target
            && a.level.is_none_or(|l| l == scene.level.id)
        {
            canvas.rect(a.rect, width, PORTAL);
        }
    }
    for wall in scene.level_walls() {
        for (a, b) in wall.segments() {
            canvas.line(a, b, hairline, WALL);
        }
    }
    for door in scene.level_doors() {
        if let Some((a, b)) = scene.wall(door.wall).and_then(|w| door.endpoints(w)) {
            canvas.line(a, b, width * 2.0, DOOR);
        }
    }
    for light in scene.level_lights() {
        let rgb = [light.color.r, light.color.g, light.color.b];
        if reach {
            canvas.circle(light.position, light.dim, width / 2.0, rgb);
        }
        canvas.dot(
            light.position.x * ppc,
            light.position.y * ppc,
            width * 2.0,
            rgb,
        );
    }
    for note in scene.level_notes() {
        canvas.dot(
            note.position.x * ppc,
            note.position.y * ppc,
            ppc * 0.3,
            NOTE,
        );
    }
    canvas.blend();
}

#[cfg(test)]
mod tests {
    use mapsloth_application::{
        document::{Document, new_scene},
        ports::SequentialIdGenerator,
        walls::{self, WallSnap},
    };

    use mapsloth_domain::{id::LightId, light::Light, wall::Blocking};

    use super::*;

    #[test]
    fn walls_are_drawn_in_red() {
        let mut ids = SequentialIdGenerator::default();
        let mut document = Document::new(new_scene(&mut ids));
        let a = WallSnap::Grid(Point::new(1.0, 1.0));
        let b = WallSnap::Grid(Point::new(5.0, 1.0));
        walls::add_wall(
            document.editor_mut(),
            &mut ids,
            &[a, b],
            Blocking::default(),
        )
        .unwrap();
        let mut image = DecodedImage {
            width: 100,
            height: 100,
            rgba: vec![0; 100 * 100 * 4],
        };
        draw(document.scene(), &mut image, 10, true);
        let at = |x: u32, y: u32| &image.rgba[((y * 100 + x) * 4) as usize..][..3];
        let expected = WALL.map(|c| (f64::from(c) * OPACITY).round() as u8);
        assert_eq!(at(30, 10), expected, "blended over black");
        assert_eq!(at(30, 30), [0, 0, 0], "away from the wall");

        // At 40 px per cell (wall at y = 40) the line is a hairline: a door
        // plank drawn on the wall, a few pixels thick, shows beside it.
        let mut image = DecodedImage {
            width: 400,
            height: 100,
            rgba: vec![0; 400 * 100 * 4],
        };
        draw(document.scene(), &mut image, 40, true);
        let at = |x: u32, y: u32| &image.rgba[((y * 400 + x) * 4) as usize..][..3];
        assert_ne!(at(120, 40), [0, 0, 0], "on the wall");
        assert_eq!(at(120, 37), [0, 0, 0], "3 px beside it");
        assert_eq!(at(120, 43), [0, 0, 0], "3 px beside it");
    }

    #[test]
    fn far_away_and_huge_shapes_finish_quickly() {
        let mut ids = SequentialIdGenerator::default();
        let mut document = Document::new(new_scene(&mut ids));
        let far = [
            WallSnap::Grid(Point::new(-1e9, 2.0)),
            WallSnap::Grid(Point::new(1e9, 2.0)),
        ];
        walls::add_wall(document.editor_mut(), &mut ids, &far, Blocking::default()).unwrap();
        let mut scene = document.scene().clone();
        let mut light = Light::torch(LightId(9), Point::new(3.0, 3.0));
        light.dim = 1e308;
        scene.lights.push(light.clone());
        light.dim = -5.0;
        scene.lights.push(light);
        let mut image = DecodedImage {
            width: 100,
            height: 100,
            rgba: vec![0; 100 * 100 * 4],
        };
        let started = std::time::Instant::now();
        draw(&scene, &mut image, 10, true);
        assert!(
            started.elapsed().as_secs() < 5,
            "took {:?}",
            started.elapsed()
        );
        let at = |x: u32, y: u32| &image.rgba[((y * 100 + x) * 4) as usize..][..3];
        assert_ne!(
            at(50, 20),
            [0, 0, 0],
            "the visible part of the wall is drawn"
        );
    }
}
