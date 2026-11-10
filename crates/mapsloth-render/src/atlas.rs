//! Texture slots for asset images in the GPU texture array: allocation,
//! least-recently-used reuse and UV rects. Pure, so it's testable without a GPU.

use std::collections::HashMap;

use mapsloth_domain::scene::ContentHash;

use crate::instances::Slot;

/// Side of one slot in pixels; images are decoded to fit.
pub const TILE: u32 = 512;
/// Side of one texture array layer in pixels.
pub const PAGE: u32 = 4096;
/// Texture array layers.
pub const PAGES: u32 = 4;
const PER_ROW: u32 = PAGE / TILE;
const PER_PAGE: u32 = PER_ROW * PER_ROW;
/// Number of assets that can be on the GPU at once.
pub const SLOTS: u32 = PER_PAGE * PAGES;

struct Entry {
    slot: u32,
    uv: Slot,
    last_used: u64,
}

/// Which asset is in which slot.
pub struct Atlas {
    entries: HashMap<ContentHash, Entry>,
    free: Vec<u32>,
    frame: u64,
    revision: u64,
}

impl Default for Atlas {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            free: (0..SLOTS).rev().collect(),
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

    /// A slot for a `width × height` image (at most [`TILE`]), reusing the
    /// least recently used one if all are taken. `None` if every slot is in
    /// use this frame.
    pub fn allocate(&mut self, hash: ContentHash, width: u32, height: u32) -> Option<u32> {
        let slot = match self.free.pop() {
            Some(slot) => slot,
            None => {
                let (victim, _) = self
                    .entries
                    .iter()
                    .filter(|(_, e)| e.last_used < self.frame)
                    .min_by_key(|(_, e)| e.last_used)?;
                let victim = victim.clone();
                self.entries.remove(&victim)?.slot
            }
        };
        let (x, y, layer) = origin(slot);
        let (w, h) = (width.min(TILE) as f32, height.min(TILE) as f32);
        let p = PAGE as f32;
        let uv = Slot {
            uv_min: [(x as f32 + 0.5) / p, (y as f32 + 0.5) / p],
            uv_max: [(x as f32 + w - 0.5) / p, (y as f32 + h - 0.5) / p],
            layer: layer as f32,
        };
        self.entries.insert(
            hash,
            Entry {
                slot,
                uv,
                last_used: self.frame,
            },
        );
        self.revision += 1;
        Some(slot)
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
}
