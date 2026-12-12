//! Objects that go to VTTs as tiles of their own instead of into the
//! baked image (ADR-0084): those on layers set to *Send as tiles* (GM
//! layers by default, as hidden tiles). Overhead layers stay in the image,
//! and so do broken pieces (a tile can't show a clipped part).

use mapsloth_domain::{
    color::Color,
    geometry::Point,
    id::{LevelId, ObjectId},
    scene::{Layer, LayerKind, PlacedObject, Scene},
};

use crate::{
    bake::with_appearance,
    ports::{AssetImages, AssetLookup, DecodedImage},
};

/// Whether `layer`'s objects go as tiles: set to, shown, not Overhead.
pub fn sends_tiles(layer: &Layer) -> bool {
    layer.tiles && layer.visible && layer.kind != LayerKind::Overhead
}

/// Whether `layer`'s tiles are hidden until the GM reveals them: GM
/// layers' are.
pub fn hidden(layer: &Layer) -> bool {
    sends_tiles(layer) && layer.kind == LayerKind::Gm
}

/// An object placed as a tile, in grid units.
#[derive(Debug, Clone, PartialEq)]
pub struct Tile {
    /// The object it is.
    pub object: ObjectId,
    /// The level it is on.
    pub level: LevelId,
    /// Its image ([`TileImage::key`]).
    pub key: String,
    /// Where its middle is.
    pub center: Point,
    /// Its size (scale included), unrotated.
    pub size: Point,
    /// Degrees clockwise.
    pub rotation: f64,
    /// Mirrored left to right.
    pub mirror: bool,
    /// Its layer's opacity.
    pub alpha: f64,
    /// Hidden until revealed (GM layers).
    pub hidden: bool,
    /// Its place in the drawing order on its level, bottom first.
    pub sort: i64,
}

/// One tile image: an asset with a look (colour, tint), unrotated and
/// unscaled; tiles of the same look share it.
#[derive(Debug, Clone, PartialEq)]
pub struct TileImage {
    /// Names the asset and look, file-name safe.
    pub key: String,
    /// The image.
    pub image: DecodedImage,
}

/// The key of `object`'s image: its asset and its look.
pub fn look_key(object: &PlacedObject) -> String {
    let hex = object.asset.as_str().trim_start_matches("sha256-");
    let asset = &hex[..hex.len().min(12)];
    let colour = |c: Option<Color>| {
        c.map_or_else(String::new, |c| {
            format!("{:02x}{:02x}{:02x}{:02x}", c.r, c.g, c.b, c.a)
        })
    };
    let (tint, mask) = (
        colour(object.appearance.tint),
        colour(object.appearance.mask_color),
    );
    if tint.is_empty() && mask.is_empty() {
        asset.to_string()
    } else {
        format!("{asset}-{tint}-{mask}")
    }
}

/// Every object of `scene` (all levels) that goes as a tile, with its
/// level and layer, bottom level first, each level in drawing order.
pub fn tiled(scene: &Scene) -> Vec<(LevelId, &Layer, &PlacedObject)> {
    let current = (scene.level.id, &scene.layers, &scene.objects);
    let others = scene
        .other_levels
        .iter()
        .map(|l| (l.info.id, &l.layers, &l.objects));
    let mut levels: Vec<_> = std::iter::once(current).chain(others).collect();
    let order: Vec<LevelId> = scene.levels().iter().map(|l| l.id).collect();
    levels.sort_by_key(|(id, _, _)| order.iter().position(|o| o == id));
    let mut out = Vec::new();
    for (level, layers, objects) in levels {
        for layer in layers.iter().filter(|l| sends_tiles(l)) {
            out.extend(
                objects
                    .iter()
                    .filter(|o| o.layer == layer.id && o.clip.is_none())
                    .map(|o| (level, layer, o)),
            );
        }
    }
    out
}

/// The tiles of `scene` and their images at about `pixels_per_cell`, and
/// `scene` without those objects (to bake). Objects whose image can't be
/// read stay in the scene: the bake draws or reports them.
pub fn split_off(
    scene: &Scene,
    assets: &dyn AssetLookup,
    images: &dyn AssetImages,
    pixels_per_cell: f64,
) -> (Scene, Vec<Tile>, Vec<TileImage>) {
    let ppc = pixels_per_cell.max(1.0);
    // The largest each look is shown: its image is made that big.
    let mut wanted: Vec<(String, &PlacedObject, f64)> = Vec::new();
    for (_, _, object) in tiled(scene) {
        let size = object.transform.size(assets.base_size(&object.asset));
        let side = size.x.abs().max(size.y.abs()) * ppc;
        let key = look_key(object);
        match wanted.iter_mut().find(|(k, _, _)| *k == key) {
            Some(entry) => entry.2 = entry.2.max(side),
            None => wanted.push((key, object, side)),
        }
    }
    let made: Vec<TileImage> = wanted
        .into_iter()
        .filter_map(|(key, object, side)| {
            let side = side.ceil().clamp(8.0, 4096.0) as u32;
            let image = images.decode(&object.asset, side).ok()?;
            let mut appearance = object.appearance;
            if !assets.colorable(&object.asset) {
                appearance.mask_color = None;
            }
            Some(TileImage {
                key,
                image: with_appearance(&image, &appearance),
            })
        })
        .collect();
    let mut tiles = Vec::new();
    let mut sort = 0i64;
    let mut level_before = None;
    let mut gone: Vec<ObjectId> = Vec::new();
    for (level, layer, object) in tiled(scene) {
        let key = look_key(object);
        if !made.iter().any(|m| m.key == key) {
            continue;
        }
        if level_before != Some(level) {
            (sort, level_before) = (0, Some(level));
        }
        let t = &object.transform;
        tiles.push(Tile {
            object: object.id,
            level,
            key,
            center: t.position,
            size: t.size(assets.base_size(&object.asset)),
            rotation: t.rotation,
            mirror: t.mirror,
            alpha: layer.opacity,
            hidden: hidden(layer),
            sort,
        });
        sort += 1;
        gone.push(object.id);
    }
    (leaving(scene, &gone), tiles, made)
}

/// `scene` without the objects that go as tiles (as far as known before
/// their images are read): what a VTT with tiles gets baked.
pub fn without(scene: &Scene) -> Scene {
    let gone: Vec<ObjectId> = tiled(scene).iter().map(|(_, _, o)| o.id).collect();
    leaving(scene, &gone)
}

/// `scene` without the objects `gone`, on every level.
fn leaving(scene: &Scene, gone: &[ObjectId]) -> Scene {
    let mut without = scene.clone();
    without.objects.retain(|o| !gone.contains(&o.id));
    for level in &mut without.other_levels {
        level.objects.retain(|o| !gone.contains(&o.id));
    }
    without
}
