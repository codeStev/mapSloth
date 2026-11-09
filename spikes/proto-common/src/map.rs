//! Toolkit-independent map state: sprite instances, texture slots, camera.

use std::collections::HashMap;

use bench_common::{Camera, Scene, gpu::SpriteInstance, image::RgbaImage};

/// Texture tile size and array page size of the map renderer.
pub const TILE: u32 = 256;
pub const PAGE: u32 = 4096;
pub const PAGES: u32 = 4;
pub const SLOTS_PER_PAGE: u32 = (PAGE / TILE) * (PAGE / TILE);
/// Slots used by the synthetic base scene; real assets start after them.
pub const BASE_TEXTURES: u32 = 200;

pub struct MapState {
    pub camera: Camera,
    pub sprites: Vec<SpriteInstance>,
    pub sprites_dirty: bool,
    /// Tiles waiting to be uploaded to the GPU: (slot, image).
    pub pending_tiles: Vec<(u32, RgbaImage)>,
    asset_slots: HashMap<u32, u32>,
    next_slot: u32,
}

/// UV rect and array layer of a texture slot (half-texel inset).
pub fn slot_uv(slot: u32) -> ([f32; 2], [f32; 2], u32) {
    let per_row = PAGE / TILE;
    let local = slot % SLOTS_PER_PAGE;
    let (x, y) = ((local % per_row) * TILE, (local / per_row) * TILE);
    let p = PAGE as f32;
    (
        [(x as f32 + 0.5) / p, (y as f32 + 0.5) / p],
        [((x + TILE) as f32 - 0.5) / p, ((y + TILE) as f32 - 0.5) / p],
        slot / SLOTS_PER_PAGE,
    )
}

impl MapState {
    /// Base scene with synthetic textures in the first slots.
    pub fn new(scene: &Scene) -> Self {
        let sprites = scene
            .sprites
            .iter()
            .map(|s| {
                let (uv_min, uv_max, layer) = slot_uv(s.texture % BASE_TEXTURES);
                SpriteInstance {
                    pos: [s.x, s.y],
                    size: s.size,
                    rotation: s.rotation.to_radians(),
                    uv_min,
                    uv_max,
                    layer,
                    _pad: 0,
                }
            })
            .collect();
        let pending_tiles = (0..BASE_TEXTURES).map(|i| (i, bench_common::textures::synth(i, TILE))).collect();
        Self {
            camera: Camera { center: (100.0, 100.0), zoom: 12.0 },
            sprites,
            sprites_dirty: true,
            pending_tiles,
            asset_slots: HashMap::new(),
            next_slot: BASE_TEXTURES,
        }
    }

    /// Places `asset` at a world position. Returns `Some(asset)` if its
    /// texture isn't loaded yet and must be decoded at `TILE` px.
    pub fn place(&mut self, asset: u32, world: (f32, f32), size: f32) -> Option<u32> {
        let mut needs_texture = None;
        let slot = *self.asset_slots.entry(asset).or_insert_with(|| {
            needs_texture = Some(asset);
            let s = self.next_slot;
            // Wrap around when full (prototype: overwrite the oldest slot).
            self.next_slot = BASE_TEXTURES + (self.next_slot + 1 - BASE_TEXTURES) % (PAGES * SLOTS_PER_PAGE - BASE_TEXTURES);
            s
        });
        let (uv_min, uv_max, layer) = slot_uv(slot);
        self.sprites.push(SpriteInstance { pos: [world.0, world.1], size, rotation: 0.0, uv_min, uv_max, layer, _pad: 0 });
        self.sprites_dirty = true;
        needs_texture
    }

    /// Texture for a placed asset arrived.
    pub fn texture_loaded(&mut self, asset: u32, image: RgbaImage) {
        if let Some(&slot) = self.asset_slots.get(&asset) {
            self.pending_tiles.push((slot, image));
        }
    }

    pub fn pan_px(&mut self, dx: f32, dy: f32) {
        self.camera.center.0 -= dx / self.camera.zoom;
        self.camera.center.1 -= dy / self.camera.zoom;
    }

    /// Zooms by `factor`, keeping the world point under `cursor` fixed.
    pub fn zoom_at(&mut self, cursor: (f32, f32), viewport: (f32, f32), factor: f32) {
        let before = self.screen_to_world(cursor, viewport);
        self.camera.zoom = (self.camera.zoom * factor).clamp(2.0, 400.0);
        let after = self.screen_to_world(cursor, viewport);
        self.camera.center.0 += before.0 - after.0;
        self.camera.center.1 += before.1 - after.1;
    }

    pub fn screen_to_world(&self, p: (f32, f32), viewport: (f32, f32)) -> (f32, f32) {
        let c = self.camera;
        (c.center.0 + (p.0 - viewport.0 / 2.0) / c.zoom, c.center.1 + (p.1 - viewport.1 / 2.0) / c.zoom)
    }
}
