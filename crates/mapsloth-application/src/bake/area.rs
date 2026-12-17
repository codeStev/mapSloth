//! Baking only an area of a map (ADR-0091): MCP close-ups and printed
//! sheets bake the whole cells around the area and cut it out, so a part
//! of a large map keeps full detail and memory stays small.

use mapsloth_domain::{
    command::{Command, ResizeMapCommand},
    geometry::Point,
    scene::{GridKind, Scene},
};

use super::{BakeError, BakeOptions, Baked, bake_part_of};
use crate::ports::{AssetImages, AssetLookup, DecodedImage};

/// `scene` cut down to the whole cells around `area` (cells: x, y, width,
/// height, within the map), content moved so they start at the map's
/// corner (an even number of rows or columns on hex grids, which
/// stagger). Returns the scene and where `area` is in it.
pub fn framed(mut scene: Scene, area: [f64; 4]) -> (Scene, [f64; 4]) {
    let size = scene.size;
    let x0 = area[0].clamp(0.0, size.x).floor();
    let y0 = area[1].clamp(0.0, size.y).floor();
    let (x0, y0) = match scene.grid.kind {
        GridKind::HexColumn => (x0 - x0.rem_euclid(2.0), y0),
        GridKind::HexRow => (x0, y0 - y0.rem_euclid(2.0)),
        GridKind::Square | GridKind::None => (x0, y0),
    };
    let x1 = (area[0] + area[2]).clamp(0.0, size.x).ceil().max(x0 + 1.0);
    let y1 = (area[1] + area[3]).clamp(0.0, size.y).ceil().max(y0 + 1.0);
    let cut = ResizeMapCommand::shifted(Point::new(x1 - x0, y1 - y0), Point::new(-x0, -y0));
    match cut.apply(&mut scene) {
        Ok(_) => (scene, [area[0] - x0, area[1] - y0, area[2], area[3]]),
        // Not expected (whole, even shifts); the whole map then.
        Err(_) => (scene, area),
    }
}

/// The pixels of `area` (cells) of a bake at `ppc` pixels per cell.
pub fn crop(image: &DecodedImage, area: [f64; 4], ppc: u32) -> DecodedImage {
    let px = |v: f64, max: u32| ((v * f64::from(ppc)).round().max(0.0) as u32).min(max);
    let (x0, y0) = (px(area[0], image.width), px(area[1], image.height));
    let (x1, y1) = (
        px(area[0] + area[2], image.width),
        px(area[1] + area[3], image.height),
    );
    let (w, h) = (x1.saturating_sub(x0).max(1), y1.saturating_sub(y0).max(1));
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in y0..(y0 + h).min(image.height) {
        let start = ((y * image.width + x0) * 4) as usize;
        let end = start + ((w.min(image.width - x0)) * 4) as usize;
        rgba.extend_from_slice(&image.rgba[start..end]);
    }
    let w = w.min(image.width - x0);
    let h = (rgba.len() / 4) as u32 / w.max(1);
    DecodedImage {
        width: w,
        height: h,
        rgba,
    }
}

/// Bakes only `area` (cells: x, y, width, height) of `scene`: the same
/// pixels as that part of a bake of the whole map.
pub fn bake_area(
    scene: &Scene,
    assets: &dyn AssetLookup,
    images: &dyn AssetImages,
    area: [f64; 4],
    options: BakeOptions,
) -> Result<Baked, BakeError> {
    area_on(scene, assets, images, area, options, false)
}

/// [`bake_area`] onto a transparent image (paper shows where nothing is
/// drawn).
pub fn bake_area_transparent(
    scene: &Scene,
    assets: &dyn AssetLookup,
    images: &dyn AssetImages,
    area: [f64; 4],
    options: BakeOptions,
) -> Result<Baked, BakeError> {
    area_on(scene, assets, images, area, options, true)
}

fn area_on(
    scene: &Scene,
    assets: &dyn AssetLookup,
    images: &dyn AssetImages,
    area: [f64; 4],
    options: BakeOptions,
    transparent: bool,
) -> Result<Baked, BakeError> {
    let (cut, inner) = framed(scene.clone(), area);
    // Where the cut's corner lay in the whole map.
    let origin = Point::new(area[0] - inner[0], area[1] - inner[1]);
    let baked = bake_part_of(&cut, assets, images, options, origin, transparent)?;
    Ok(Baked {
        image: crop(&baked.image, inner, options.pixels_per_cell),
        ..baked
    })
}
