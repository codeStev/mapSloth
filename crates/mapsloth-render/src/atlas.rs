//! Texture slots for asset images in the GPU texture array: allocation,
//! least-recently-used reuse and UV rects. Pure, so it's testable without a GPU.

use std::collections::HashMap;

use mapsloth_domain::scene::ContentHash;

use crate::instances::Slot;

/// Side of one slot in pixels.
pub const TILE: u32 = 512;
/// Side of one texture array layer in pixels.
pub const PAGE: u32 = 4096;
/// Texture array layers.
pub const PAGES: u32 = 4;
/// The longest side of a texture shown in detail, in pixels.
const DETAIL: u32 = 2048;
/// The most slots one asset takes.
const BLOCK: u32 = 4;
const PER_ROW: u32 = PAGE / TILE;
const PER_PAGE: u32 = PER_ROW * PER_ROW;
/// Number of slots: as many assets of one slot can be on the GPU at once.
pub const SLOTS: u32 = PER_PAGE * PAGES;

struct Entry {
    /// The slots it takes: a block of the page's grid.
    slots: Vec<u32>,
    uv: Slot,
    last_used: u64,
}

/// Which asset is in which slots.
pub struct Atlas {
    entries: HashMap<ContentHash, Entry>,
    /// What each slot holds.
    slots: Vec<Option<ContentHash>>,
    frame: u64,
    revision: u64,
}

impl Default for Atlas {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            slots: vec![None; SLOTS as usize],
            frame: 0,
            revision: 0,
        }
    }
}

/// Pixel origin and layer of a slot.
pub fn origin(slot: u32) -> (u32, u32, u32) {
    let local = slot % PER_PAGE;
    (
        (local % PER_ROW) * TILE,
        (local / PER_ROW) * TILE,
        slot / PER_PAGE,
    )
}

/// How many slots an image of this size takes across and down.
pub fn block(width: u32, height: u32) -> (u32, u32) {
    (width.div_ceil(TILE).max(1), height.div_ceil(TILE).max(1))
}

/// How large to load a repeated texture of `width × height` pixels (its
/// longest side): as sharp as fits in [`BLOCK`] slots (ADR-0133), so a wall
/// strip of 2112 × 85 keeps nearly every pixel.
pub fn detail_side(width: f64, height: f64) -> u32 {
    let longest = width.max(height).max(1.0);
    let fits = |side: u32| {
        let scale = (f64::from(side) / longest).min(1.0);
        let (w, h) = block(
            (width * scale).ceil() as u32,
            (height * scale).ceil() as u32,
        );
        w * h <= BLOCK
    };
    [DETAIL, DETAIL / 2]
        .into_iter()
        .find(|side| fits(*side))
        .unwrap_or(TILE)
}

impl Atlas {
    /// Starts a frame: slots used in it won't be reused until the next one.
    pub fn begin_frame(&mut self) {
        self.frame += 1;
    }

    /// Changes whenever an asset gets or loses a slot.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The asset's slot, marking it as used this frame.
    pub fn touch(&mut self, hash: &ContentHash) -> Option<Slot> {
        let frame = self.frame;
        self.entries.get_mut(hash).map(|e| {
            e.last_used = frame;
            e.uv
        })
    }

    /// The asset's slot without marking it.
    pub fn get(&self, hash: &ContentHash) -> Option<Slot> {
        self.entries.get(hash).map(|e| e.uv)
    }

    /// Slots for a `width × height` image, the first of them returned,
    /// reusing the least recently used ones if none are free. `None` if
    /// it would take slots in use this frame.
    pub fn allocate(&mut self, hash: ContentHash, width: u32, height: u32) -> Option<u32> {
        let (across, down) = block(width, height);
        let slots = (0..SLOTS)
            .filter_map(|first| Self::block_at(first, across, down))
            .map(|slots| (self.last_used(&slots), slots))
            .filter(|(used, _)| used.is_none_or(|used| used < self.frame))
            .min_by_key(|(used, _)| *used)?
            .1;
        for slot in &slots {
            if let Some(old) = self.slots[*slot as usize].take()
                && let Some(entry) = self.entries.remove(&old)
            {
                for slot in entry.slots {
                    self.slots[slot as usize] = None;
                }
            }
        }
        for slot in &slots {
            self.slots[*slot as usize] = Some(hash.clone());
        }
        let first = *slots.first()?;
        let (x, y, layer) = origin(first);
        let p = PAGE as f32;
        let uv = Slot {
            uv_min: [(x as f32 + 0.5) / p, (y as f32 + 0.5) / p],
            uv_max: [
                (x as f32 + width as f32 - 0.5) / p,
                (y as f32 + height as f32 - 0.5) / p,
            ],
            layer: layer as f32,
        };
        let last_used = self.frame;
        self.entries.insert(
            hash,
            Entry {
                slots,
                uv,
                last_used,
            },
        );
        self.revision += 1;
        Some(first)
    }

    /// The slots of a block from `first` on, if the page has room there.
    fn block_at(first: u32, across: u32, down: u32) -> Option<Vec<u32>> {
        let local = first % PER_PAGE;
        let fits = local % PER_ROW + across <= PER_ROW && local / PER_ROW + down <= PER_ROW;
        fits.then(|| {
            (0..down)
                .flat_map(|y| (0..across).map(move |x| first + y * PER_ROW + x))
                .collect()
        })
    }

    /// When one of `slots` was last used (`None`: all free).
    fn last_used(&self, slots: &[u32]) -> Option<u64> {
        let used = |slot: &u32| {
            let hash = self.slots[*slot as usize].as_ref()?;
            self.entries.get(hash).map(|e| e.last_used)
        };
        slots.iter().filter_map(used).max()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hash(n: u32) -> ContentHash {
        ContentHash::parse(&format!("sha256-{n:064x}")).unwrap()
    }

    #[test]
    fn slots_cover_the_pages() {
        assert_eq!(origin(0), (0, 0, 0));
        assert_eq!(origin(9), (TILE, TILE, 0));
        assert_eq!(origin(PER_PAGE + 1), (TILE, 0, 1));
    }

    #[test]
    fn uv_rect_covers_only_the_image() {
        let mut atlas = Atlas::default();
        atlas.begin_frame();
        atlas.allocate(hash(1), 256, 512).unwrap();
        let uv = atlas.get(&hash(1)).unwrap();
        assert!((uv.uv_max[0] - (255.5 / 4096.0)).abs() < 1e-6);
        assert!((uv.uv_max[1] - (511.5 / 4096.0)).abs() < 1e-6);
    }

    #[test]
    fn least_recently_used_slot_is_reused_but_not_within_a_frame() {
        let mut atlas = Atlas::default();
        atlas.begin_frame();
        for n in 0..SLOTS {
            atlas.allocate(hash(n), 8, 8).unwrap();
        }
        assert_eq!(
            atlas.allocate(hash(9999), 8, 8),
            None,
            "everything is in use this frame"
        );

        atlas.begin_frame();
        for n in 1..SLOTS {
            atlas.touch(&hash(n));
        }
        let rev = atlas.revision();
        assert!(atlas.allocate(hash(9999), 8, 8).is_some());
        assert!(
            atlas.get(&hash(0)).is_none(),
            "the one not used this frame was replaced"
        );
        assert!(atlas.revision() > rev);
    }

    #[test]
    fn a_long_texture_takes_a_row_of_slots_and_makes_room_for_itself() {
        let mut atlas = Atlas::default();
        atlas.begin_frame();
        for n in 0..SLOTS {
            atlas.allocate(hash(n), 8, 8).unwrap();
        }
        atlas.begin_frame();
        for n in (0..SLOTS).filter(|n| !(16..20).contains(n)) {
            atlas.touch(&hash(n));
        }
        assert_eq!(atlas.allocate(hash(9999), 2048, 85), Some(16));
        assert!((16..20).all(|n| atlas.get(&hash(n)).is_none()));
        let uv = atlas.get(&hash(9999)).unwrap();
        assert!((uv.uv_max[0] - 2047.5 / 4096.0).abs() < 1e-6);
        // Its slots go together.
        atlas.begin_frame();
        for n in (0..SLOTS).filter(|n| !(16..20).contains(n)) {
            atlas.touch(&hash(n));
        }
        assert!(atlas.allocate(hash(5000), 8, 8).is_some());
        assert!(atlas.get(&hash(9999)).is_none());
        for n in 5001..5004 {
            assert!(atlas.allocate(hash(n), 8, 8).is_some(), "{n}");
        }
        assert!(atlas.allocate(hash(5004), 8, 8).is_none(), "all in use");
    }

    #[test]
    fn repeated_textures_are_as_sharp_as_four_slots_allow() {
        assert_eq!(detail_side(2112.0, 85.0), 2048);
        assert_eq!(detail_side(2048.0, 2048.0), 1024);
        assert_eq!(detail_side(4096.0, 2048.0), 1024);
        assert_eq!(detail_side(256.0, 256.0), 2048, "loaded as it is");
    }
}
