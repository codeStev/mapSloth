//! Painted terrain: up to [`SLOTS`] tileable textures blended by a weight
//! map (a splat map) that covers the whole scene.

use crate::{geometry::Point, opaque::Opaque, scene::ContentHash};

/// Number of terrain texture slots.
pub const SLOTS: usize = 4;

/// Weight samples per grid cell along each axis for new terrain.
pub const SAMPLES_PER_CELL: u32 = 4;

/// The scene's terrain: slot textures and per-sample weights.
#[derive(Debug, Clone, PartialEq)]
pub struct Terrain {
    /// Texture per slot (`None` = unused).
    pub slots: [Option<ContentHash>; SLOTS],
    /// Texture scale per slot: 1.0 repeats the texture at its native size.
    pub scales: [f64; SLOTS],
    /// Weight samples per grid cell along each axis.
    pub samples_per_cell: u32,
    /// Samples along x.
    pub width: u32,
    /// Samples along y.
    pub height: u32,
    /// Row-major weights, one byte per slot per sample (0..=255).
    pub weights: Vec<[u8; SLOTS]>,
    /// File content not modeled by the domain.
    pub opaque: Opaque,
}

impl Terrain {
    /// Terrain for a map of `size` cells, all weight on slot 0.
    pub fn new(size: Point) -> Self {
        let width = (size.x.max(0.0) * SAMPLES_PER_CELL as f64).ceil() as u32 + 1;
        let height = (size.y.max(0.0) * SAMPLES_PER_CELL as f64).ceil() as u32 + 1;
        Self {
            slots: Default::default(),
            scales: [1.0; SLOTS],
            samples_per_cell: SAMPLES_PER_CELL,
            width,
            height,
            weights: vec![[255, 0, 0, 0]; (width * height) as usize],
            opaque: Opaque::default(),
        }
    }

    /// This terrain for a map of `size` cells, anchored at the top left:
    /// samples outside are cut off, new ones get all weight on slot 0.
    pub fn resized(&self, size: Point) -> Self {
        let mut out = Self::new(size);
        let spc = self.samples_per_cell.max(1);
        out.samples_per_cell = spc;
        out.width = (size.x.max(0.0) * spc as f64).ceil() as u32 + 1;
        out.height = (size.y.max(0.0) * spc as f64).ceil() as u32 + 1;
        out.weights = vec![[255, 0, 0, 0]; (out.width * out.height) as usize];
        for y in 0..out.height.min(self.height) {
            for x in 0..out.width.min(self.width) {
                let to = out.index(x, y);
                out.weights[to] = self.weights[self.index(x, y)];
            }
        }
        out.slots = self.slots.clone();
        out.scales = self.scales;
        out.opaque = self.opaque.clone();
        out
    }

    /// Whether any slot has a texture.
    pub fn is_used(&self) -> bool {
        self.slots.iter().any(Option::is_some)
    }

    /// The sample index of sample `(x, y)`.
    pub fn index(&self, x: u32, y: u32) -> usize {
        (y * self.width + x) as usize
    }
}

/// A rectangular block of weights (for painting and undo).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeightPatch {
    /// First sample column.
    pub x: u32,
    /// First sample row.
    pub y: u32,
    /// Columns.
    pub width: u32,
    /// Rows.
    pub height: u32,
    /// Row-major weights.
    pub weights: Vec<[u8; SLOTS]>,
}

impl WeightPatch {
    /// The part of `terrain` this patch covers (its current weights).
    pub fn read_from(&self, terrain: &Terrain) -> WeightPatch {
        let mut weights = Vec::with_capacity((self.width * self.height) as usize);
        for row in 0..self.height {
            for col in 0..self.width {
                weights.push(terrain.weights[terrain.index(self.x + col, self.y + row)]);
            }
        }
        WeightPatch {
            weights,
            ..self.clone()
        }
    }

    /// Writes the patch into `terrain`.
    pub fn write_to(&self, terrain: &mut Terrain) {
        for row in 0..self.height {
            for col in 0..self.width {
                let i = terrain.index(self.x + col, self.y + row);
                terrain.weights[i] = self.weights[(row * self.width + col) as usize];
            }
        }
    }

    /// Whether the patch lies inside `terrain`.
    pub fn fits(&self, terrain: &Terrain) -> bool {
        self.x + self.width <= terrain.width
            && self.y + self.height <= terrain.height
            && self.weights.len() == (self.width * self.height) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_terrain_covers_the_map_with_slot_zero() {
        let t = Terrain::new(Point::new(2.0, 1.0));
        assert_eq!((t.width, t.height), (9, 5));
        assert!(t.weights.iter().all(|w| *w == [255, 0, 0, 0]));
        assert!(!t.is_used());
    }

    #[test]
    fn patches_round_trip() {
        let mut t = Terrain::new(Point::new(2.0, 2.0));
        let patch = WeightPatch {
            x: 1,
            y: 2,
            width: 2,
            height: 1,
            weights: vec![[0, 255, 0, 0], [0, 0, 255, 0]],
        };
        assert!(patch.fits(&t));
        let before = patch.read_from(&t);
        patch.write_to(&mut t);
        assert_eq!(t.weights[t.index(2, 2)], [0, 0, 255, 0]);
        before.write_to(&mut t);
        assert_eq!(t, Terrain::new(Point::new(2.0, 2.0)));
    }
}
