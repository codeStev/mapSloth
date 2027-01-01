//! Painted terrain: any number (up to [`MAX_SLOTS`]) of tileable textures
//! blended by a weight map (a splat map) that covers the whole scene
//! (ADR-0028, ADR-0049). The same splat map paints on layers (ADR-0056):
//! there it starts transparent.

use crate::{
    color::Color,
    geometry::Point,
    id::{LayerId, ObjectId, PaintId},
    opaque::Opaque,
    scene::ContentHash,
};

/// Where a splat map lies: the level's ground terrain, below every layer,
/// or a paint sheet on a layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Surface {
    /// The level's terrain.
    #[default]
    Ground,
    /// A paint sheet.
    Paint(PaintId),
}

/// A paint sheet: a splat map on a layer, transparent where nothing is
/// painted, drawn above the layer's fills and in the layer's object order
/// right above `above` (ADR-0056).
#[derive(Debug, Clone, PartialEq)]
pub struct Paint {
    /// Stable id.
    pub id: PaintId,
    /// The layer it is on.
    pub layer: LayerId,
    /// The object it lies on (in the layer's order); `None`, or an object
    /// that isn't on the layer any more: under all the layer's objects.
    pub above: Option<ObjectId>,
    /// Slots and weights.
    pub terrain: Terrain,
}

/// Most terrain texture slots a terrain may have.
pub const MAX_SLOTS: usize = 32;

/// Weight samples per grid cell along each axis for new terrain.
pub const SAMPLES_PER_CELL: u32 = 4;

/// The scene's terrain: slot textures and per-sample weights.
#[derive(Debug, Clone, PartialEq)]
pub struct Terrain {
    /// Texture per slot (`None` = unused); at least one slot.
    pub slots: Vec<Option<ContentHash>>,
    /// Texture scale per slot (as many as slots): 1.0 repeats the texture
    /// at its native size.
    pub scales: Vec<f64>,
    /// Plain colour per slot (as many as slots), painted where the slot
    /// has no texture (ADR-0051).
    pub colors: Vec<Option<Color>>,
    /// Weight samples per grid cell along each axis.
    pub samples_per_cell: u32,
    /// Samples along x.
    pub width: u32,
    /// Samples along y.
    pub height: u32,
    /// Row-major weights, one byte per slot per sample (0..=255; a sample's
    /// weights sum to at most 255, ADR-0045).
    pub weights: Vec<u8>,
    /// File content not modeled by the domain.
    pub opaque: Opaque,
}

impl Terrain {
    /// Terrain with one slot for a map of `size` cells, all weight on it.
    pub fn new(size: Point) -> Self {
        Self::with_slots(size, 1)
    }

    /// Samples along x and y of new terrain for a map of `size` cells,
    /// [`SAMPLES_PER_CELL`] per cell.
    pub fn samples_for(size: Point) -> (u32, u32) {
        let along = |cells: f64| (cells.max(0.0) * SAMPLES_PER_CELL as f64).ceil() as u32 + 1;
        (along(size.x), along(size.y))
    }

    /// Terrain with `slots` empty slots (1 to [`MAX_SLOTS`]) for a map of
    /// `size` cells, all weight on the first.
    pub fn with_slots(size: Point, slots: usize) -> Self {
        let slots = slots.clamp(1, MAX_SLOTS);
        let (width, height) = Self::samples_for(size);
        Self {
            slots: vec![None; slots],
            scales: vec![1.0; slots],
            colors: vec![None; slots],
            samples_per_cell: SAMPLES_PER_CELL,
            width,
            height,
            weights: base_samples(slots, (width * height) as usize),
            opaque: Opaque::default(),
        }
    }

    /// One slot like [`Terrain::new`], but transparent everywhere (paint on
    /// a layer starts so).
    pub fn transparent(size: Point) -> Self {
        let mut t = Self::new(size);
        t.weights.fill(0);
        t
    }

    /// Number of slots.
    pub fn slot_count(&self) -> usize {
        self.slots.len()
    }

    /// This terrain for a map of `size` cells, anchored at the top left:
    /// samples outside are cut off, new ones get all weight on slot 0.
    pub fn resized(&self, size: Point) -> Self {
        self.reframed(size, (0, 0), true)
    }

    /// [`Terrain::resized`] for paint: new samples are transparent.
    pub fn resized_transparent(&self, size: Point) -> Self {
        self.reframed(size, (0, 0), false)
    }

    /// This terrain for a map of `size` cells whose content moved by
    /// `offset` whole cells (right and down positive), e.g. after cells were
    /// added at the left or top: samples that end up outside are cut off,
    /// new ones get all weight on slot 0 (`base`) or none (paint).
    pub fn reframed(&self, size: Point, offset: (i64, i64), base: bool) -> Self {
        let n = self.slot_count();
        let spc = self.samples_per_cell.max(1);
        let width = (size.x.max(0.0) * spc as f64).ceil() as u32 + 1;
        let height = (size.y.max(0.0) * spc as f64).ceil() as u32 + 1;
        let mut out = Self {
            slots: self.slots.clone(),
            scales: self.scales.clone(),
            colors: self.colors.clone(),
            samples_per_cell: spc,
            width,
            height,
            weights: if base {
                base_samples(n, (width * height) as usize)
            } else {
                vec![0; n * (width * height) as usize]
            },
            opaque: self.opaque.clone(),
        };
        let (dx, dy) = (offset.0 * i64::from(spc), offset.1 * i64::from(spc));
        for y in 0..height {
            let from_y = i64::from(y) - dy;
            if from_y < 0 || from_y >= i64::from(self.height) {
                continue;
            }
            for x in 0..width {
                let from_x = i64::from(x) - dx;
                if from_x < 0 || from_x >= i64::from(self.width) {
                    continue;
                }
                let to = out.index(x, y);
                out.sample_mut(to)
                    .copy_from_slice(self.sample(self.index(from_x as u32, from_y as u32)));
            }
        }
        out
    }

    /// Whether any slot has a texture or a colour.
    pub fn is_used(&self) -> bool {
        self.slots.iter().any(Option::is_some) || self.colors.iter().any(Option::is_some)
    }

    /// The sample index of sample `(x, y)`.
    pub fn index(&self, x: u32, y: u32) -> usize {
        (y * self.width + x) as usize
    }

    /// The weights of sample `i`, one per slot.
    pub fn sample(&self, i: usize) -> &[u8] {
        let n = self.slot_count();
        &self.weights[i * n..(i + 1) * n]
    }

    /// The weights of sample `i`, to change them.
    pub fn sample_mut(&mut self, i: usize) -> &mut [u8] {
        let n = self.slot_count();
        &mut self.weights[i * n..(i + 1) * n]
    }

    /// This terrain with one more slot at the end (no weight anywhere);
    /// `None` at [`MAX_SLOTS`].
    pub fn with_slot_added(&self, texture: Option<ContentHash>, scale: f64) -> Option<Self> {
        let n = self.slot_count();
        if n >= MAX_SLOTS {
            return None;
        }
        let mut out = self.clone();
        out.slots.push(texture);
        out.scales.push(scale);
        out.colors.push(None);
        out.weights = self
            .weights
            .chunks(n)
            .flat_map(|s| s.iter().copied().chain(std::iter::once(0)))
            .collect();
        Some(out)
    }

    /// This terrain without slot `index`; what was painted with it goes to
    /// the first remaining slot (the base), so nothing turns transparent.
    /// `None` for an unknown slot or the last one.
    pub fn with_slot_removed(&self, index: usize) -> Option<Self> {
        self.without_slot(index, true)
    }

    /// [`Terrain::with_slot_removed`] for paint: what was painted with the
    /// slot disappears (turns transparent).
    pub fn with_slot_dropped(&self, index: usize) -> Option<Self> {
        self.without_slot(index, false)
    }

    fn without_slot(&self, index: usize, keep: bool) -> Option<Self> {
        let n = self.slot_count();
        if index >= n || n < 2 {
            return None;
        }
        let base = usize::from(index == 0);
        let mut out = self.clone();
        out.slots.remove(index);
        out.scales.remove(index);
        out.colors.remove(index);
        out.weights = self
            .weights
            .chunks(n)
            .flat_map(|s| {
                let moved = if keep { s[index] } else { 0 };
                s.iter()
                    .enumerate()
                    .filter(move |(k, _)| *k != index)
                    .map(move |(k, &w)| {
                        if k == base {
                            w.saturating_add(moved)
                        } else {
                            w
                        }
                    })
            })
            .collect();
        Some(out)
    }
}

/// `count` samples of `slots` weights each, all on the first slot.
fn base_samples(slots: usize, count: usize) -> Vec<u8> {
    let mut sample = vec![0; slots];
    sample[0] = 255;
    sample.repeat(count)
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
    /// Weights per sample (the terrain's slot count).
    pub slots: usize,
    /// Row-major weights, `slots` per sample.
    pub weights: Vec<u8>,
}

impl WeightPatch {
    /// The part of `terrain` this patch covers (its current weights).
    pub fn read_from(&self, terrain: &Terrain) -> WeightPatch {
        let mut weights = Vec::with_capacity((self.width * self.height) as usize * self.slots);
        for row in 0..self.height {
            for col in 0..self.width {
                weights
                    .extend_from_slice(terrain.sample(terrain.index(self.x + col, self.y + row)));
            }
        }
        WeightPatch {
            weights,
            ..self.clone()
        }
    }

    /// Writes the patch into `terrain`.
    pub fn write_to(&self, terrain: &mut Terrain) {
        let n = self.slots;
        for row in 0..self.height {
            for col in 0..self.width {
                let i = terrain.index(self.x + col, self.y + row);
                let k = (row * self.width + col) as usize * n;
                terrain
                    .sample_mut(i)
                    .copy_from_slice(&self.weights[k..k + n]);
            }
        }
    }

    /// Whether the patch lies inside `terrain` and has its slots.
    pub fn fits(&self, terrain: &Terrain) -> bool {
        self.slots == terrain.slot_count()
            && self.x + self.width <= terrain.width
            && self.y + self.height <= terrain.height
            && self.weights.len() == (self.width * self.height) as usize * self.slots
    }

    /// The weights of patch sample `i`.
    pub fn sample(&self, i: usize) -> &[u8] {
        &self.weights[i * self.slots..(i + 1) * self.slots]
    }

    /// The weights of patch sample `i`, to change them.
    pub fn sample_mut(&mut self, i: usize) -> &mut [u8] {
        let n = self.slots;
        &mut self.weights[i * n..(i + 1) * n]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_terrain_covers_the_map_with_slot_zero() {
        let t = Terrain::with_slots(Point::new(2.0, 1.0), 4);
        assert_eq!((t.width, t.height), (9, 5));
        assert!(t.weights.chunks(4).all(|w| w == [255, 0, 0, 0]));
        assert!(!t.is_used());
        assert_eq!(Terrain::new(Point::new(2.0, 1.0)).slot_count(), 1);
    }

    #[test]
    fn patches_round_trip() {
        let mut t = Terrain::with_slots(Point::new(2.0, 2.0), 4);
        let patch = WeightPatch {
            x: 1,
            y: 2,
            width: 2,
            height: 1,
            slots: 4,
            weights: vec![0, 255, 0, 0, 0, 0, 255, 0],
        };
        assert!(patch.fits(&t));
        let before = patch.read_from(&t);
        patch.write_to(&mut t);
        assert_eq!(t.sample(t.index(2, 2)), [0, 0, 255, 0]);
        before.write_to(&mut t);
        assert_eq!(t, Terrain::with_slots(Point::new(2.0, 2.0), 4));
    }

    #[test]
    fn slots_are_added_and_removed_keeping_what_is_painted() {
        let mut t = Terrain::with_slots(Point::new(1.0, 1.0), 2);
        let i = t.index(1, 1);
        t.sample_mut(i).copy_from_slice(&[55, 200]);
        let grown = t.with_slot_added(None, 2.0).unwrap();
        assert_eq!(grown.slot_count(), 3);
        assert_eq!(grown.sample(i), [55, 200, 0]);
        assert_eq!(grown.scales, [1.0, 1.0, 2.0]);
        let shrunk = grown.with_slot_removed(1).unwrap();
        assert_eq!(shrunk.sample(i), [255, 0], "its paint goes to the base");
        let first_gone = grown.with_slot_removed(0).unwrap();
        assert_eq!(first_gone.sample(i), [255, 0], "…or to the next one");
        assert!(
            Terrain::new(Point::new(1.0, 1.0))
                .with_slot_removed(0)
                .is_none()
        );
        let full = Terrain::with_slots(Point::new(1.0, 1.0), MAX_SLOTS);
        assert!(full.with_slot_added(None, 1.0).is_none());
    }
}
