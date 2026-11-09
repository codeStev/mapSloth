//! Synthetic battlemap scene in grid units, with a uniform-grid spatial index.

use rand::{Rng, SeedableRng, rngs::StdRng};

/// World size in grid cells (square).
pub const WORLD: f32 = 200.0;
const CELL: f32 = 8.0;
const CELLS: usize = (WORLD / CELL) as usize;
const MAX_SPRITE: f32 = 3.0;

pub struct Sprite {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub rotation: f32,
    pub texture: u32,
}

pub struct Wall {
    pub points: Vec<(f32, f32)>,
    bbox: (f32, f32, f32, f32),
}

impl Wall {
    pub fn intersects(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> bool {
        let (a, b, c, d) = self.bbox;
        a <= x1 && c >= x0 && b <= y1 && d >= y0
    }
}

pub struct Light {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    pub hue: f32,
}

pub struct Scene {
    pub sprites: Vec<Sprite>,
    pub walls: Vec<Wall>,
    pub lights: Vec<Light>,
    grid: Vec<Vec<u32>>,
}

impl Scene {
    pub fn generate(n_sprites: usize, unique: u32, n_walls: usize, n_lights: usize) -> Self {
        let mut rng = StdRng::seed_from_u64(42);
        let sprites: Vec<Sprite> = (0..n_sprites)
            .map(|_| Sprite {
                x: rng.random_range(0.0..WORLD),
                y: rng.random_range(0.0..WORLD),
                size: rng.random_range(0.5..MAX_SPRITE),
                rotation: rng.random_range(0.0..360.0),
                texture: rng.random_range(0..unique),
            })
            .collect();

        let walls = (0..n_walls)
            .map(|_| {
                let mut x = rng.random_range(0.0..WORLD).round();
                let mut y = rng.random_range(0.0..WORLD).round();
                let mut points = vec![(x, y)];
                for k in 0..rng.random_range(2..6) {
                    let len = rng.random_range(2.0..10.0f32).round();
                    if k % 2 == 0 {
                        x += len
                    } else {
                        y += len
                    }
                    points.push((x, y));
                }
                let bbox = points.iter().fold(
                    (f32::MAX, f32::MAX, f32::MIN, f32::MIN),
                    |(a, b, c, d), &(x, y)| (a.min(x), b.min(y), c.max(x), d.max(y)),
                );
                Wall { points, bbox }
            })
            .collect();

        let lights = (0..n_lights)
            .map(|_| Light {
                x: rng.random_range(0.0..WORLD),
                y: rng.random_range(0.0..WORLD),
                radius: rng.random_range(2.0..10.0),
                hue: rng.random_range(0.05..0.15),
            })
            .collect();

        let mut grid = vec![Vec::new(); CELLS * CELLS];
        for (i, s) in sprites.iter().enumerate() {
            grid[cell_index(s.x, s.y)].push(i as u32);
        }
        Self {
            sprites,
            walls,
            lights,
            grid,
        }
    }

    /// Indices of sprites possibly visible in the rect, in placement (draw) order.
    pub fn query(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> Vec<u32> {
        let m = MAX_SPRITE / 2.0;
        let cx0 = cell_coord(x0 - m);
        let cy0 = cell_coord(y0 - m);
        let cx1 = cell_coord(x1 + m);
        let cy1 = cell_coord(y1 + m);
        let mut out = Vec::new();
        for cy in cy0..=cy1 {
            for cx in cx0..=cx1 {
                for &i in &self.grid[cy * CELLS + cx] {
                    let s = &self.sprites[i as usize];
                    let h = s.size / 2.0;
                    if s.x + h >= x0 && s.x - h <= x1 && s.y + h >= y0 && s.y - h <= y1 {
                        out.push(i);
                    }
                }
            }
        }
        out.sort_unstable();
        out
    }
}

fn cell_coord(v: f32) -> usize {
    ((v / CELL).floor().max(0.0) as usize).min(CELLS - 1)
}

fn cell_index(x: f32, y: f32) -> usize {
    cell_coord(y) * CELLS + cell_coord(x)
}
