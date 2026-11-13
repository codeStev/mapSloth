//! Use case: baking the map into one image (for exports, ADR-0027). Pure
//! CPU compositing, so it runs anywhere (no GPU or window needed) and can
//! be tested: floor fills, then objects bottom to top, with rotation,
//! scale, mirroring, tint, recolored masks and layer opacity.

use std::{
    collections::{HashMap, HashSet},
    fmt,
    sync::Arc,
};

use mapsloth_domain::{
    color::Color,
    command::{Command, SwitchLevelCommand},
    door::Door,
    fill::Fill,
    fluid::FluidKind,
    geometry::{Point, polygon_contains, rotate},
    id::LevelId,
    level::{Level, LevelInfo, on_level},
    path::Path,
    scene::{ContentHash, Layer, PLACEHOLDER_SIZE, PlacedObject, Scene},
    terrain::Terrain,
    wall::Wall,
};

use crate::{
    fluids::{self, FluidField},
    layers, levels, paths,
    ports::{ASSET_PIXELS_PER_CELL, AssetImages, AssetLibrary, AssetLookup, DecodedImage},
    terrain, walls,
};

/// Largest side of a baked image, in pixels (what VTTs and GPUs accept).
pub const MAX_SIDE: u32 = 16_384;

/// Background where nothing covers the map.
const BACKGROUND: [u8; 4] = [40, 44, 40, 255];

/// How to bake.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BakeOptions {
    /// Pixels per grid cell in the image.
    pub pixels_per_cell: u32,
}

impl Default for BakeOptions {
    fn default() -> Self {
        Self {
            pixels_per_cell: 100,
        }
    }
}

/// A baked map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Baked {
    /// The image (RGBA, straight alpha).
    pub image: DecodedImage,
    /// Pixels per grid cell.
    pub pixels_per_cell: u32,
    /// Assets that couldn't be decoded and were left out.
    pub missing: Vec<ContentHash>,
}

/// Why baking failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BakeError {
    /// The image would exceed [`MAX_SIDE`]; lower the resolution.
    TooLarge {
        /// Width it would have.
        width: u64,
        /// Height it would have.
        height: u64,
    },
    /// The map has no area.
    Empty,
}

impl fmt::Display for BakeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge { width, height } => write!(
                f,
                "the image would be {width} × {height} px (at most {MAX_SIDE} per side); lower the resolution"
            ),
            Self::Empty => write!(f, "the map has no area"),
        }
    }
}

impl std::error::Error for BakeError {}

/// An RGBA canvas with straight alpha.
struct Canvas {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl Canvas {
    /// A canvas for a map of `size` cells at `ppc` pixels per cell.
    fn for_map(size: Point, ppc: f64, background: [u8; 4]) -> Result<Self, BakeError> {
        let (w, h) = ((size.x * ppc).ceil() as u64, (size.y * ppc).ceil() as u64);
        if w == 0 || h == 0 {
            return Err(BakeError::Empty);
        }
        if w > MAX_SIDE as u64 || h > MAX_SIDE as u64 {
            return Err(BakeError::TooLarge {
                width: w,
                height: h,
            });
        }
        Ok(Self {
            width: w as u32,
            height: h as u32,
            rgba: background.repeat((w * h) as usize),
        })
    }

    /// Blends a premultiplied color (0..=1) over pixel `(x, y)`.
    fn blend(&mut self, x: u32, y: u32, src: [f32; 4]) {
        if src[3] <= 0.0 {
            return;
        }
        let i = ((y * self.width + x) * 4) as usize;
        let dst = &mut self.rgba[i..i + 4];
        let da = dst[3] as f32 / 255.0;
        let out_a = src[3] + da * (1.0 - src[3]);
        for c in 0..3 {
            let d = dst[c] as f32 / 255.0 * da;
            let v = (src[c] + d * (1.0 - src[3])) / out_a.max(1e-6);
            dst[c] = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
        dst[3] = (out_a.clamp(0.0, 1.0) * 255.0).round() as u8;
    }
}

/// Bilinear sample of `image` at `(u, v)` in 0..1 (wrapping when `tile`),
/// premultiplied, 0..=1.
fn sample(image: &DecodedImage, u: f64, v: f64, tile: bool) -> [f32; 4] {
    let (w, h) = (image.width as f64, image.height as f64);
    let (x, y) = (u * w - 0.5, v * h - 0.5);
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = ((x - x0) as f32, (y - y0) as f32);
    let texel = |xi: f64, yi: f64| -> [f32; 4] {
        let (xi, yi) = if tile {
            (xi.rem_euclid(w), yi.rem_euclid(h))
        } else {
            (xi.clamp(0.0, w - 1.0), yi.clamp(0.0, h - 1.0))
        };
        let i = ((yi as u32 * image.width + xi as u32) * 4) as usize;
        let p = &image.rgba[i..i + 4];
        let a = p[3] as f32 / 255.0;
        [
            p[0] as f32 / 255.0 * a,
            p[1] as f32 / 255.0 * a,
            p[2] as f32 / 255.0 * a,
            a,
        ]
    };
    let (a, b, c, d) = (
        texel(x0, y0),
        texel(x0 + 1.0, y0),
        texel(x0, y0 + 1.0),
        texel(x0 + 1.0, y0 + 1.0),
    );
    let mut out = [0.0; 4];
    for k in 0..4 {
        let top = a[k] + (b[k] - a[k]) * fx;
        let bottom = c[k] + (d[k] - c[k]) * fx;
        out[k] = top + (bottom - top) * fy;
    }
    out
}

fn unit(c: Color) -> [f32; 4] {
    [c.r, c.g, c.b, c.a].map(|v| v as f32 / 255.0)
}

/// Decoded images by (asset, size), each decoded once per bake.
struct Images<'a> {
    source: &'a dyn AssetImages,
    cache: HashMap<(ContentHash, u32), Option<Arc<DecodedImage>>>,
    missing: Vec<ContentHash>,
}

impl Images<'_> {
    fn get(&mut self, hash: &ContentHash, max_side: u32) -> Option<Arc<DecodedImage>> {
        let max_side = max_side.clamp(8, 8192);
        let source = self.source;
        let missing = &mut self.missing;
        self.cache
            .entry((hash.clone(), max_side))
            .or_insert_with(|| match source.decode(hash, max_side) {
                Ok(image) if image.width > 0 && image.height > 0 => Some(Arc::new(image)),
                _ => {
                    if !missing.contains(hash) {
                        missing.push(hash.clone());
                    }
                    None
                }
            })
            .clone()
    }
}

/// [`AssetLookup`] straight from the library (for baking away from the UI,
/// e.g. on a background thread with its own library connection).
pub struct LibraryLookup<'a> {
    library: &'a dyn AssetLibrary,
    cache: std::cell::RefCell<HashMap<ContentHash, (Point, bool, bool)>>,
}

impl<'a> LibraryLookup<'a> {
    /// Looks assets up in `library`.
    pub fn new(library: &'a dyn AssetLibrary) -> Self {
        Self {
            library,
            cache: Default::default(),
        }
    }

    fn info(&self, hash: &ContentHash) -> (Point, bool, bool) {
        if let Some(info) = self.cache.borrow().get(hash) {
            return *info;
        }
        let info = match self.library.asset(hash) {
            Ok(Some(a)) if a.width > 0 && a.height > 0 => (
                Point::new(
                    a.width as f64 / ASSET_PIXELS_PER_CELL,
                    a.height as f64 / ASSET_PIXELS_PER_CELL,
                ),
                a.colorable,
                a.wall_mounted,
            ),
            _ => (PLACEHOLDER_SIZE, false, false),
        };
        self.cache.borrow_mut().insert(hash.clone(), info);
        info
    }
}

impl AssetLookup for LibraryLookup<'_> {
    fn base_size(&self, hash: &ContentHash) -> Point {
        self.info(hash).0
    }

    fn texture(&self, _: &ContentHash) -> Option<Arc<DecodedImage>> {
        None
    }

    fn colorable(&self, hash: &ContentHash) -> bool {
        self.info(hash).1
    }

    fn wall_mounted(&self, hash: &ContentHash) -> bool {
        self.info(hash).2
    }
}

/// One level's baked image.
#[derive(Debug, Clone, PartialEq)]
pub struct LevelBake {
    /// The level.
    pub info: LevelInfo,
    /// Its art, baked; split bakes: what lies below the first Overhead/GM
    /// layer (ADR-0044).
    pub baked: Baked,
    /// Split bakes: the layers from the first Overhead/GM layer on, on a
    /// transparent image (`None`: nothing there, or not split).
    pub foreground: Option<Baked>,
}

/// Which part of a level a bake draws (ADR-0044).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    /// Everything.
    All,
    /// Ground, paths, liquids, the layers below the first Overhead/GM
    /// layer and wall art.
    Below,
    /// The layers from the first Overhead/GM layer on.
    Above,
}

/// `scene` seen from level `id`: that level's art in the art fields, so
/// the level-filtered views give its walls, lights and portals.
pub fn level_view(scene: &Scene, id: LevelId) -> Option<Scene> {
    let mut view = scene.clone();
    SwitchLevelCommand { to: id }.apply(&mut view).ok()?;
    Some(view)
}

/// The levels the current level looks down on, bottom first (ADR-0052):
/// the lower ones on its side of the ground, as Foundry shows them.
pub fn levels_below(scene: &Scene) -> Vec<LevelId> {
    let all = scene.levels();
    levels::looks_down_on(&all, &scene.level)
        .into_iter()
        .map(|l| l.id)
        .collect()
}

/// What the levels below the current one are baked from: equal keys bake
/// equal images (edits on the current level don't change it).
#[derive(Debug, Clone, PartialEq)]
pub struct BelowKey {
    levels: Vec<Level>,
    walls: Vec<Wall>,
    doors: Vec<Door>,
    size: Point,
}

/// The [`BelowKey`] of `scene`'s current level; `None` if nothing is below.
pub fn below_key(scene: &Scene) -> Option<BelowKey> {
    let ids = levels_below(scene);
    if ids.is_empty() {
        return None;
    }
    Some(BelowKey {
        levels: scene
            .other_levels
            .iter()
            .filter(|l| ids.contains(&l.info.id))
            .cloned()
            .collect(),
        // Only walls drawn there (and their doors) show below.
        walls: walls_on(scene, &ids).cloned().collect(),
        doors: scene
            .doors
            .iter()
            .filter(|d| walls_on(scene, &ids).any(|w| w.id == d.wall))
            .cloned()
            .collect(),
        size: scene.size,
    })
}

/// Walls on any of `levels`.
fn walls_on<'a>(scene: &'a Scene, levels: &'a [LevelId]) -> impl Iterator<Item = &'a Wall> {
    scene
        .walls
        .iter()
        .filter(|w| levels.iter().any(|&l| on_level(&w.levels, l)))
}

/// Bakes the levels below the current one ([`levels_below`]) into one
/// image, the lowest on the map's background and each above over it, for
/// showing under the current level. `None` if nothing is below.
pub fn bake_below(
    scene: &Scene,
    assets: &dyn AssetLookup,
    images: &dyn AssetImages,
    options: BakeOptions,
) -> Result<Option<Baked>, BakeError> {
    let ids = levels_below(scene);
    if ids.is_empty() {
        return Ok(None);
    }
    let ppc = options.pixels_per_cell.max(1) as f64;
    let mut canvas = Canvas::for_map(scene.size, ppc, BACKGROUND)?;
    let mut images = Images {
        source: images,
        cache: HashMap::new(),
        missing: Vec::new(),
    };
    for view in ids.into_iter().filter_map(|id| level_view(scene, id)) {
        draw_scene(&mut canvas, &mut images, &view, assets, ppc, Part::All);
    }
    Ok(Some(Baked {
        image: DecodedImage {
            width: canvas.width,
            height: canvas.height,
            rgba: canvas.rgba,
        },
        pixels_per_cell: options.pixels_per_cell.max(1),
        missing: images.missing,
    }))
}

/// The drawn (not see-through) parts of a level's bake as outlines with
/// holes, in grid units, for a map of `size` cells: on a level above
/// another, what tokens can stand on (ADR-0052). Specks smaller than a
/// quarter cell are left out.
pub fn drawn_shapes(baked: &Baked, size: Point) -> Vec<(Vec<Point>, Vec<Vec<Point>>)> {
    let image = &baked.image;
    if image.rgba.len() < (image.width as usize) * (image.height as usize) * 4 {
        return Vec::new();
    }
    let mut field = FluidField::dry(size);
    let ppc = f64::from(baked.pixels_per_cell.max(1));
    for y in 0..field.height {
        for x in 0..field.width {
            let p = field.position(x, y);
            let (px, py) = ((p.x * ppc).floor(), (p.y * ppc).floor());
            let inside =
                px >= 0.0 && py >= 0.0 && (px as u32) < image.width && (py as u32) < image.height;
            let alpha = if inside {
                image.rgba[((py as u32 * image.width + px as u32) * 4 + 3) as usize]
            } else {
                0
            };
            field.values[y * field.width + x] = if alpha >= 128 { 1.0 } else { 0.0 };
        }
    }
    let area = |ring: &[Point]| {
        let n = ring.len();
        (0..n)
            .map(|i| {
                let (a, b) = (ring[i], ring[(i + 1) % n]);
                a.x * b.y - b.x * a.y
            })
            .sum::<f64>()
            .abs()
            / 2.0
    };
    fluids::shapes(field.contours())
        .into_iter()
        .filter(|(outline, _)| area(outline) >= 0.25)
        .collect()
}

/// Bakes every level, bottom first.
pub fn bake_levels(
    scene: &Scene,
    assets: &dyn AssetLookup,
    images: &dyn AssetImages,
    options: BakeOptions,
) -> Result<Vec<LevelBake>, BakeError> {
    let ids: Vec<LevelId> = scene.levels().iter().map(|l| l.id).collect();
    ids.into_iter()
        .filter_map(|id| level_view(scene, id))
        .map(|view| {
            Ok(LevelBake {
                info: view.level.clone(),
                baked: bake(&view, assets, images, options)?,
                foreground: None,
            })
        })
        .collect()
}

/// Bakes every level, bottom first, split into a background and a
/// foreground (ADR-0044): levels above the ground (bottom elevation above
/// 0) are transparent where nothing is drawn, the ground and underground
/// levels opaque; foregrounds are always transparent.
pub fn bake_levels_split(
    scene: &Scene,
    assets: &dyn AssetLookup,
    images: &dyn AssetImages,
    options: BakeOptions,
) -> Result<Vec<LevelBake>, BakeError> {
    let ids: Vec<LevelId> = scene.levels().iter().map(|l| l.id).collect();
    ids.into_iter()
        .filter_map(|id| level_view(scene, id))
        .map(|view| {
            // The lowest level on each side of the ground is opaque; the
            // others are see-through where nothing is drawn (ADR-0052).
            let base = levels::is_base(&scene.levels(), &view.level);
            let background = if base { BACKGROUND } else { [0, 0, 0, 0] };
            let baked = bake_on(&view, assets, images, options, background, Part::Below)?;
            let foreground = if has_overhead_art(&view) {
                Some(bake_on(
                    &view,
                    assets,
                    images,
                    options,
                    [0, 0, 0, 0],
                    Part::Above,
                )?)
            } else {
                None
            };
            Ok(LevelBake {
                info: view.level.clone(),
                baked,
                foreground,
            })
        })
        .collect()
}

/// Whether any visible layer from the first Overhead/GM one on holds art.
fn has_overhead_art(scene: &Scene) -> bool {
    let plan = layers::draw_plan(scene);
    scene.layers[plan.walls_before.min(scene.layers.len())..]
        .iter()
        .filter(|l| l.visible)
        .any(|l| {
            scene.objects.iter().any(|o| o.layer == l.id)
                || scene.fills.iter().any(|f| f.layer == l.id)
        })
}

/// Bakes `scene` at `options.pixels_per_cell`.
pub fn bake(
    scene: &Scene,
    assets: &dyn AssetLookup,
    images: &dyn AssetImages,
    options: BakeOptions,
) -> Result<Baked, BakeError> {
    bake_on(scene, assets, images, options, BACKGROUND, Part::All)
}

/// Bakes `scene` onto a transparent image (previews such as prefabs).
pub fn bake_transparent(
    scene: &Scene,
    assets: &dyn AssetLookup,
    images: &dyn AssetImages,
    options: BakeOptions,
) -> Result<Baked, BakeError> {
    bake_on(scene, assets, images, options, [0, 0, 0, 0], Part::All)
}

fn bake_on(
    scene: &Scene,
    assets: &dyn AssetLookup,
    images: &dyn AssetImages,
    options: BakeOptions,
    background: [u8; 4],
    part: Part,
) -> Result<Baked, BakeError> {
    let ppc = options.pixels_per_cell.max(1) as f64;
    let mut canvas = Canvas::for_map(scene.size, ppc, background)?;
    let mut images = Images {
        source: images,
        cache: HashMap::new(),
        missing: Vec::new(),
    };
    draw_scene(&mut canvas, &mut images, scene, assets, ppc, part);
    Ok(Baked {
        image: DecodedImage {
            width: canvas.width,
            height: canvas.height,
            rgba: canvas.rgba,
        },
        pixels_per_cell: options.pixels_per_cell.max(1),
        missing: images.missing,
    })
}

/// Draws `scene`'s art (`part` of it) onto `canvas`.
fn draw_scene(
    canvas: &mut Canvas,
    images: &mut Images,
    scene: &Scene,
    assets: &dyn AssetLookup,
    ppc: f64,
    part: Part,
) {
    let (below, above) = (part != Part::Above, part != Part::Below);
    if let Some(terrain) = terrain::drawn(scene).filter(|_| below) {
        draw_terrain(canvas, terrain, assets, images, ppc);
    }
    // Layer by layer (ADR-0043): each its fills, then its objects.
    let plan = layers::draw_plan(scene);
    let walls = walls::level_art(scene, assets);
    let draw_layer = |canvas: &mut Canvas, images: &mut Images, layer: &Layer| {
        if !layer.visible {
            return;
        }
        let opacity = layer.opacity as f32;
        for fill in scene.fills.iter().filter(|f| f.layer == layer.id) {
            draw_fill(canvas, fill, assets, images, ppc, opacity);
        }
        for object in scene.objects.iter().filter(|o| o.layer == layer.id) {
            draw_object(canvas, object, assets, images, ppc, opacity);
        }
    };
    if below {
        for layer in &scene.layers[..plan.ground] {
            draw_layer(canvas, images, layer);
        }
        for path in &scene.paths {
            draw_path(canvas, path, assets, images, ppc);
        }
        draw_fluids(canvas, scene, ppc);
    }
    for (i, layer) in scene.layers.iter().enumerate().skip(plan.ground) {
        if i == plan.walls_before && below {
            for piece in &walls {
                draw_path(canvas, piece, assets, images, ppc);
            }
        }
        // Below the first Overhead/GM layer: the background part.
        if (i < plan.walls_before && below) || (i >= plan.walls_before && above) {
            draw_layer(canvas, images, layer);
        }
    }
    if plan.walls_before >= scene.layers.len() && below {
        for piece in &walls {
            draw_path(canvas, piece, assets, images, ppc);
        }
    }
}

/// Blends the terrain's slot textures by their weights over the map.
fn draw_terrain(
    canvas: &mut Canvas,
    t: &Terrain,
    assets: &dyn AssetLookup,
    images: &mut Images,
    ppc: f64,
) {
    // Per slot: the image, its visible part (objects lose their transparent
    // border) and the size one tile of that part covers.
    type Slot = (Arc<DecodedImage>, [f64; 4], Point);
    let slots: Vec<Option<Slot>> = (0..t.slot_count())
        .map(|i| {
            let hash = t.slots[i].as_ref()?;
            let base = assets.base_size(hash);
            let full = (base.x.max(base.y) * t.scales[i] * ppc).ceil() as u32;
            let image = images.get(hash, full)?;
            let part = terrain::visible_part(&image);
            let tile = Point::new(
                (base.x * (part[2] - part[0]) * t.scales[i]).max(0.01),
                (base.y * (part[3] - part[1]) * t.scales[i]).max(0.01),
            );
            Some((image, part, tile))
        })
        .collect();
    // Slots without a texture paint their plain colour (premultiplied).
    let colors: Vec<Option<[f32; 4]>> = t
        .colors
        .iter()
        .map(|c| {
            c.map(|c| {
                let [r, g, b, a] = unit(c);
                [r * a, g * a, b * a, a]
            })
        })
        .collect();
    let mut weights = vec![0.0f32; t.slot_count()];
    let at = |slot: &Slot, world: Point| {
        let (image, part, tile) = slot;
        let (u, v) = (world.x / tile.x, world.y / tile.y);
        if *part == [0.0, 0.0, 1.0, 1.0] {
            sample(image, u, v, true)
        } else {
            let (fu, fv) = (u.rem_euclid(1.0), v.rem_euclid(1.0));
            sample(
                image,
                part[0] + fu * (part[2] - part[0]),
                part[1] + fv * (part[3] - part[1]),
                false,
            )
        }
    };
    for y in 0..canvas.height {
        for x in 0..canvas.width {
            let world = Point::new((x as f64 + 0.5) / ppc, (y as f64 + 0.5) / ppc);
            terrain::weights_into(t, world, &mut weights);
            let mut sum = [0.0f32; 4];
            // The base slot shows through where another slot's texture is
            // transparent (as in the editor).
            let mut base = [0.0f32; 4];
            let mut through = 0.0f32;
            for (i, (slot, &w)) in slots.iter().zip(&weights).enumerate() {
                if w <= 0.0 && i > 0 {
                    continue;
                }
                let c = match (slot, colors.get(i).copied().flatten()) {
                    (Some(slot), _) => at(slot, world),
                    (None, Some(color)) => color,
                    (None, None) => continue,
                };
                if i == 0 {
                    base = c;
                } else {
                    through += w * (1.0 - c[3]);
                }
                for k in 0..4 {
                    sum[k] += c[k] * w;
                }
            }
            for k in 0..4 {
                sum[k] += base[k] * through;
            }
            canvas.blend(x, y, sum);
        }
    }
}

/// Draws a path (or a wall's art): the same mitred strip triangles the
/// editor draws, each pixel once, with the texture repeated along it.
fn draw_path(
    canvas: &mut Canvas,
    path: &Path,
    assets: &dyn AssetLookup,
    images: &mut Images,
    ppc: f64,
) {
    let strip = paths::strip(path);
    if strip.is_empty() {
        return;
    }
    let base = assets.base_size(&path.texture);
    let tile = (path.width * base.x / base.y.max(0.01)).max(0.01);
    let Some(texture) = images.get(&path.texture, (path.width.max(tile) * ppc).ceil() as u32)
    else {
        return;
    };
    let fade = path.fade.clamp(0.01, 1.0) as f32;
    // Where triangles meet, a pixel is drawn once.
    let mut drawn = HashSet::new();
    let edge = |a: Point, b: Point, p: Point| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
    for t in strip.chunks_exact(3) {
        let [a, b, c] = [t[0].position, t[1].position, t[2].position];
        let area = edge(a, b, c);
        if area.abs() < 1e-12 {
            continue;
        }
        let x0 = (a.x.min(b.x).min(c.x) * ppc).floor().max(0.0) as u32;
        let x1 = ((a.x.max(b.x).max(c.x) * ppc)
            .ceil()
            .min(canvas.width as f64))
        .max(0.0) as u32;
        let y0 = (a.y.min(b.y).min(c.y) * ppc).floor().max(0.0) as u32;
        let y1 = ((a.y.max(b.y).max(c.y) * ppc)
            .ceil()
            .min(canvas.height as f64))
        .max(0.0) as u32;
        for y in y0..y1 {
            for x in x0..x1 {
                let p = Point::new((x as f64 + 0.5) / ppc, (y as f64 + 0.5) / ppc);
                let (wa, wb) = (edge(b, c, p) / area, edge(c, a, p) / area);
                let wc = 1.0 - wa - wb;
                if wa < -1e-9 || wb < -1e-9 || wc < -1e-9 || !drawn.insert((x, y)) {
                    continue;
                }
                let along = wa * t[0].along + wb * t[1].along + wc * t[2].along;
                let across =
                    (wa * t[0].across + wb * t[1].across + wc * t[2].across).clamp(0.0, 1.0);
                let alpha = smoothstep(0.0, fade, (across.min(1.0 - across) * 2.0) as f32);
                let u = (along / tile).rem_euclid(1.0);
                let col = sample(&texture, u, across, true);
                canvas.blend(
                    x,
                    y,
                    [
                        col[0] * alpha,
                        col[1] * alpha,
                        col[2] * alpha,
                        col[3] * alpha,
                    ],
                );
            }
        }
    }
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Liquids, shaded like the editor's still frame: shallow to deep color,
/// foam along the shore. Channels: water (and custom), lava, swamp, acid.
fn draw_fluids(canvas: &mut Canvas, scene: &Scene, ppc: f64) {
    if scene.fluids.is_empty() {
        return;
    }
    const SHALLOW: [[f32; 3]; 4] = [
        [0.22, 0.48, 0.62],
        [1.0, 0.55, 0.12],
        [0.36, 0.42, 0.20],
        [0.55, 0.92, 0.25],
    ];
    const DEEP: [[f32; 3]; 4] = [
        [0.06, 0.20, 0.38],
        [0.75, 0.16, 0.03],
        [0.16, 0.20, 0.10],
        [0.20, 0.55, 0.08],
    ];
    let channel = |kind: &FluidKind| match kind {
        FluidKind::Water | FluidKind::Custom(_) => 0,
        FluidKind::Lava => 1,
        FluidKind::Swamp => 2,
        FluidKind::Acid => 3,
    };
    let fields: Vec<Option<FluidField>> = (0..4)
        .map(|c| {
            let of: Vec<_> = scene
                .fluids
                .iter()
                .filter(|f| channel(&f.kind) == c)
                .collect();
            (!of.is_empty()).then(|| FluidField::of(scene.size, of))
        })
        .collect();
    for y in 0..canvas.height {
        for x in 0..canvas.width {
            let p = Point::new((x as f64 + 0.5) / ppc, (y as f64 + 0.5) / ppc);
            for (i, field) in fields.iter().enumerate() {
                let Some(field) = field else { continue };
                let f = field.at(p);
                let cover = smoothstep(0.45, 0.55, f);
                if cover <= 0.0 {
                    continue;
                }
                let deep = smoothstep(0.55, 1.0, f);
                let foam =
                    (1.0 - smoothstep(0.55, 0.68, f)) * if i == 0 || i == 3 { 0.55 } else { 0.25 };
                let mut c = [0.0f32; 3];
                for k in 0..3 {
                    let base = SHALLOW[i][k] + (DEEP[i][k] - SHALLOW[i][k]) * deep;
                    c[k] = base + (0.93 - base) * foam;
                }
                let a = cover * if i == 1 { 1.0 } else { 0.88 };
                canvas.blend(x, y, [c[0] * a, c[1] * a, c[2] * a, a]);
            }
        }
    }
}

/// Fills the polygon row by row (even-odd rule, pixel centers).
fn draw_fill(
    canvas: &mut Canvas,
    fill: &Fill,
    assets: &dyn AssetLookup,
    images: &mut Images,
    ppc: f64,
    opacity: f32,
) {
    let base = assets.base_size(&fill.texture);
    let tile = Point::new(
        (base.x * fill.scale).max(0.01),
        (base.y * fill.scale).max(0.01),
    );
    let tile_px = (tile.x.max(tile.y) * ppc).ceil() as u32;
    let Some(texture) = images.get(&fill.texture, tile_px) else {
        return;
    };
    let tint = fill.tint.map_or([1.0; 4], unit);
    // Tinted (colorable) textures are shading only, like in the editor:
    // grey ones and red masks alike take the tint.
    let tinted = tint[..3].iter().any(|c| (c - tint[3]).abs() > f32::EPSILON);
    let points: Vec<Point> = fill
        .polygon
        .iter()
        .map(|p| Point::new(p.x * ppc, p.y * ppc))
        .collect();
    let Some(bounds) = fill.bounds() else {
        return;
    };
    let y0 = ((bounds.min.y * ppc).floor().max(0.0)) as u32;
    let y1 = ((bounds.max.y * ppc).ceil().min(canvas.height as f64)) as u32;
    let n = points.len();
    let mut crossings = Vec::new();
    for y in y0..y1 {
        let cy = y as f64 + 0.5;
        crossings.clear();
        for i in 0..n {
            let (a, b) = (points[i], points[(i + 1) % n]);
            if (a.y > cy) != (b.y > cy) {
                crossings.push(a.x + (cy - a.y) / (b.y - a.y) * (b.x - a.x));
            }
        }
        crossings.sort_by(f64::total_cmp);
        for pair in crossings.chunks(2) {
            let [from, to] = pair else { continue };
            let x0 = (from - 0.5).ceil().max(0.0) as u32;
            let x1 = ((to - 0.5).floor() + 1.0).min(canvas.width as f64).max(0.0) as u32;
            for x in x0..x1 {
                let (wx, wy) = ((x as f64 + 0.5) / ppc, cy / ppc);
                let mut c = sample(&texture, wx / tile.x, wy / tile.y, true);
                if tinted {
                    let shade = c[0].max(c[1]).max(c[2]);
                    c = [shade, shade, shade, c[3]];
                }
                let k = tint[3] * opacity;
                canvas.blend(
                    x,
                    y,
                    [
                        c[0] * tint[0] * k,
                        c[1] * tint[1] * k,
                        c[2] * tint[2] * k,
                        c[3] * k,
                    ],
                );
            }
        }
    }
}

/// Draws an object's image into its rotated rectangle.
fn draw_object(
    canvas: &mut Canvas,
    o: &PlacedObject,
    assets: &dyn AssetLookup,
    images: &mut Images,
    ppc: f64,
    opacity: f32,
) {
    let t = &o.transform;
    let size = t.size(assets.base_size(&o.asset));
    let side_px = (size.x.max(size.y) * ppc).ceil() as u32;
    let Some(image) = images.get(&o.asset, side_px) else {
        return;
    };
    let tint = o.appearance.tint.map_or([1.0; 4], unit);
    let mask = o
        .appearance
        .mask_color
        .filter(|_| assets.colorable(&o.asset))
        .map(unit);
    // A piece's outline is smaller than the whole image's rectangle.
    let outline = o.outline(assets.base_size(&o.asset));
    let Some(&first) = outline.first() else {
        return;
    };
    let (mut min, mut max) = (first, first);
    for c in outline {
        min = Point::new(min.x.min(c.x), min.y.min(c.y));
        max = Point::new(max.x.max(c.x), max.y.max(c.y));
    }
    let x0 = (min.x * ppc).floor().max(0.0) as u32;
    let x1 = ((max.x * ppc).ceil().min(canvas.width as f64)).max(0.0) as u32;
    let y0 = (min.y * ppc).floor().max(0.0) as u32;
    let y1 = ((max.y * ppc).ceil().min(canvas.height as f64)).max(0.0) as u32;
    for y in y0..y1 {
        for x in x0..x1 {
            let world = Point::new((x as f64 + 0.5) / ppc, (y as f64 + 0.5) / ppc);
            let local = rotate(
                Point::new(world.x - t.position.x, world.y - t.position.y),
                -t.rotation,
            );
            let mut u = local.x / size.x + 0.5;
            let v = local.y / size.y + 0.5;
            if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
                continue;
            }
            if t.mirror {
                u = 1.0 - u;
            }
            let mut shade = 1.0;
            if let Some(clip) = &o.clip {
                if !polygon_contains(clip, Point::new(u, v)) {
                    continue;
                }
                // Cut edges are darkened like cracks (as in the editor).
                let px = Point::new(size.x * ppc, size.y * ppc);
                let d = crack_distance(clip, Point::new(u, v), px);
                shade = 1.0 - 0.6 * (1.0 - smoothstep(0.0, 1.8, d as f32));
            }
            let mut c = sample(&image, u, v, false);
            if let Some(m) = mask {
                c = recolor(c, m);
            }
            for v in &mut c[..3] {
                *v *= shade;
            }
            let k = tint[3] * opacity;
            canvas.blend(
                x,
                y,
                [
                    c[0] * tint[0] * k,
                    c[1] * tint[1] * k,
                    c[2] * tint[2] * k,
                    c[3] * k,
                ],
            );
        }
    }
}

/// Distance in pixels from `uv` to the nearest crack edge of `clip` (edges
/// along the image's own border aren't cracks); `px` is the image's size
/// in pixels.
fn crack_distance(clip: &[Point], uv: Point, px: Point) -> f64 {
    let border = |a: Point, b: Point| {
        let on = |p: f64, q: f64| (p - q).abs() < 1e-4 && !(1e-4..=0.9999).contains(&p);
        on(a.x, b.x) || on(a.y, b.y)
    };
    let scaled = |p: Point| Point::new(p.x * px.x, p.y * px.y);
    let p = scaled(uv);
    let n = clip.len();
    (0..n)
        .filter(|&i| !border(clip[i], clip[(i + 1) % n]))
        .map(|i| {
            let (a, b) = (scaled(clip[i]), scaled(clip[(i + 1) % n]));
            let (abx, aby) = (b.x - a.x, b.y - a.y);
            let len2 = (abx * abx + aby * aby).max(1e-12);
            let t = (((p.x - a.x) * abx + (p.y - a.y) * aby) / len2).clamp(0.0, 1.0);
            (p.x - a.x - abx * t).hypot(p.y - a.y - aby * t)
        })
        .fold(f64::INFINITY, f64::min)
}

/// Recolors a pure-red (Dungeondraft mask) sample with `mask`, keeping its
/// shading; other colors stay. Works on premultiplied values.
fn recolor(c: [f32; 4], mask: [f32; 4]) -> [f32; 4] {
    if c[3] <= 0.0 || c[1] > 0.004 * c[3] || c[2] > 0.004 * c[3] || c[0] <= 0.0 {
        return c;
    }
    let shade = c[0];
    [mask[0] * shade, mask[1] * shade, mask[2] * shade, c[3]]
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use mapsloth_domain::{
        fluid::Fluid,
        geometry::Transform,
        id::{FillId, FluidId, LayerId, ObjectId, PathId, SceneId, WallId},
        opaque::Opaque,
        scene::{Grid, Layer, LayerKind},
    };

    use super::*;
    use crate::ports::AssetError;

    fn hash(n: u8) -> ContentHash {
        ContentHash::parse(&format!("sha256-{}", format!("{n:02x}").repeat(32))).unwrap()
    }

    /// Asset 1: a 2 × 2 px image, red on the left, blue on the right.
    /// Asset 2: a pure-red (mask) pixel. Everything is 1 × 1 cell.
    struct Fake {
        decodes: AtomicUsize,
    }

    impl AssetImages for Fake {
        fn decode(&self, h: &ContentHash, _: u32) -> Result<DecodedImage, AssetError> {
            self.decodes.fetch_add(1, Ordering::Relaxed);
            if *h == hash(1) {
                let (r, b) = ([255, 0, 0, 255], [0, 0, 255, 255]);
                Ok(DecodedImage {
                    width: 2,
                    height: 2,
                    rgba: [r, b, r, b].concat(),
                })
            } else if *h == hash(2) {
                Ok(DecodedImage {
                    width: 1,
                    height: 1,
                    rgba: vec![128, 0, 0, 255],
                })
            } else if *h == hash(3) {
                // An object-like texture: green, see-through, green.
                let (g, clear) = ([0, 255, 0, 255], [0, 0, 0, 0]);
                Ok(DecodedImage {
                    width: 3,
                    height: 1,
                    rgba: [g, clear, g].concat(),
                })
            } else {
                Err(AssetError::UnknownAsset(h.clone()))
            }
        }
    }

    impl AssetLookup for Fake {
        fn base_size(&self, _: &ContentHash) -> Point {
            Point::new(1.0, 1.0)
        }
        fn texture(&self, _: &ContentHash) -> Option<Arc<DecodedImage>> {
            None
        }
        fn colorable(&self, h: &ContentHash) -> bool {
            *h == hash(2)
        }
    }

    fn scene() -> Scene {
        Scene::new(
            SceneId(1),
            "t",
            Grid::default(),
            Point::new(4.0, 2.0),
            vec![
                Layer::new(LayerId(1), "Floor", LayerKind::Raster),
                Layer::new(LayerId(2), "Objects", LayerKind::Objects),
            ],
        )
    }

    fn object(id: u128, asset: u8, x: f64, y: f64) -> PlacedObject {
        PlacedObject {
            id: ObjectId(id),
            layer: LayerId(2),
            asset: hash(asset),
            transform: Transform::at(Point::new(x, y)),
            appearance: Default::default(),
            clip: None,
            opaque: Opaque::default(),
        }
    }

    fn pixel(b: &Baked, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * b.image.width + x) * 4) as usize;
        b.image.rgba[i..i + 4].try_into().unwrap()
    }

    fn fake() -> Fake {
        Fake {
            decodes: AtomicUsize::new(0),
        }
    }

    #[test]
    fn every_level_is_baked_with_its_own_art() {
        let f = fake();
        let mut s = scene();
        s.objects.push(object(1, 1, 0.5, 0.5));
        let upper = Level {
            info: LevelInfo {
                id: LevelId(7),
                name: "Upper".into(),
                elevation: 10.0,
                height: 10.0,
            },
            layers: s.layers.clone(),
            objects: Vec::new(),
            fills: Vec::new(),
            terrain: None,
            fluids: Vec::new(),
            paths: Vec::new(),
            opaque: Opaque::default(),
        };
        s.other_levels.push(upper);
        let bakes = bake_levels(
            &s,
            &f,
            &f,
            BakeOptions {
                pixels_per_cell: 10,
            },
        )
        .unwrap();
        let names: Vec<&str> = bakes.iter().map(|b| b.info.name.as_str()).collect();
        assert_eq!(names, ["Ground floor", "Upper"]);
        assert!(
            pixel(&bakes[0].baked, 1, 5)[0] > 200,
            "the object is on the ground floor"
        );
        assert_eq!(pixel(&bakes[1].baked, 1, 5), BACKGROUND, "not upstairs");
    }

    #[test]
    fn upper_levels_see_the_levels_below_but_not_the_cellar() {
        let f = fake();
        let mut s = scene();
        s.objects.push(object(1, 1, 0.5, 0.5));
        let level = |id, elevation| Level {
            info: LevelInfo {
                id: LevelId(id),
                name: format!("L{id}"),
                elevation,
                height: 10.0,
            },
            layers: s.layers.clone(),
            objects: Vec::new(),
            fills: Vec::new(),
            terrain: None,
            fluids: Vec::new(),
            paths: Vec::new(),
            opaque: Opaque::default(),
        };
        let (cellar, upper) = (level(5, -10.0), level(7, 10.0));
        s.other_levels = vec![cellar, upper];
        s.level_index = 1;
        let options = BakeOptions {
            pixels_per_cell: 10,
        };
        assert!(levels_below(&s).is_empty(), "the ground sees nothing below");
        assert!(bake_below(&s, &f, &f, options).unwrap().is_none());

        SwitchLevelCommand { to: LevelId(7) }.apply(&mut s).unwrap();
        assert_eq!(levels_below(&s), [LevelId(0)], "not the cellar");
        let key = below_key(&s);
        assert!(key.is_some());
        let below = bake_below(&s, &f, &f, options).unwrap().unwrap();
        assert!(pixel(&below, 1, 5)[0] > 200, "the ground's object shows");
        assert_eq!(pixel(&below, 35, 15), BACKGROUND, "opaque elsewhere");

        // Edits upstairs don't change what's below.
        s.objects.push(object(2, 1, 3.5, 3.5));
        s.walls.push(Wall {
            id: WallId(9),
            points: vec![Point::new(0.0, 0.0), Point::new(2.0, 0.0)],
            blocks: Default::default(),
            levels: vec![LevelId(7)],
            style: None,
            thickness: None,
            opaque: Opaque::default(),
        });
        assert_eq!(below_key(&s), key);
    }

    #[test]
    fn drawn_shapes_trace_what_is_drawn_with_holes() {
        // 4 × 2 cells at 10 px: a 3 × 1 cell block and a one-pixel speck.
        let ppc = 10u32;
        let (w, h) = (40u32, 20u32);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        let mut set = |x: u32, y: u32| rgba[((y * w + x) * 4 + 3) as usize] = 255;
        for y in 0..10 {
            for x in 0..30 {
                set(x, y);
            }
        }
        set(35, 15);
        let baked = Baked {
            image: DecodedImage {
                width: w,
                height: h,
                rgba,
            },
            pixels_per_cell: ppc,
            missing: Vec::new(),
        };
        let shapes = drawn_shapes(&baked, Point::new(4.0, 2.0));
        assert_eq!(shapes.len(), 1, "the speck is left out");
        let (outline, holes) = &shapes[0];
        assert!(holes.is_empty());
        let (min_x, max_x) = outline
            .iter()
            .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.x), b.max(p.x)));
        assert!(min_x < 0.2 && (max_x - 3.0).abs() < 0.3, "{min_x}..{max_x}");
    }

    #[test]
    fn size_follows_the_resolution_and_is_limited() {
        let f = fake();
        let b = bake(
            &scene(),
            &f,
            &f,
            BakeOptions {
                pixels_per_cell: 10,
            },
        )
        .unwrap();
        assert_eq!((b.image.width, b.image.height), (40, 20));
        assert_eq!(pixel(&b, 0, 0), BACKGROUND);
        let mut huge = scene();
        huge.size = Point::new(1000.0, 10.0);
        assert!(matches!(
            bake(
                &huge,
                &f,
                &f,
                BakeOptions {
                    pixels_per_cell: 100
                }
            ),
            Err(BakeError::TooLarge { .. })
        ));
    }

    #[test]
    fn objects_are_drawn_rotated_and_mirrored() {
        let f = fake();
        let mut s = scene();
        s.objects.push(object(1, 1, 0.5, 0.5));
        let mut turned = object(2, 1, 1.5, 0.5);
        turned.transform.rotation = 180.0;
        s.objects.push(turned);
        let mut mirrored = object(3, 1, 2.5, 0.5);
        mirrored.transform.mirror = true;
        s.objects.push(mirrored);
        let b = bake(
            &s,
            &f,
            &f,
            BakeOptions {
                pixels_per_cell: 10,
            },
        )
        .unwrap();
        let red_left = pixel(&b, 1, 5);
        assert!(red_left[0] > 200 && red_left[2] < 50, "{red_left:?}");
        let turned_left = pixel(&b, 11, 5);
        assert!(turned_left[2] > 200, "rotated 180°: blue on the left");
        let mirrored_left = pixel(&b, 21, 5);
        assert!(mirrored_left[2] > 200, "mirrored: blue on the left");
        assert_eq!(pixel(&b, 35, 15), BACKGROUND);
    }

    #[test]
    fn a_clipped_piece_draws_only_its_part() {
        let f = fake();
        let mut s = scene();
        // The image's left (red) half, also when mirrored (then on the right).
        let left_half = vec![
            Point::new(0.0, 0.0),
            Point::new(0.5, 0.0),
            Point::new(0.5, 1.0),
            Point::new(0.0, 1.0),
        ];
        let mut piece = object(1, 1, 0.5, 0.5);
        piece.clip = Some(left_half.clone());
        s.objects.push(piece);
        let mut mirrored = object(2, 1, 1.5, 0.5);
        mirrored.transform.mirror = true;
        mirrored.clip = Some(left_half);
        s.objects.push(mirrored);
        let b = bake(
            &s,
            &f,
            &f,
            BakeOptions {
                pixels_per_cell: 10,
            },
        )
        .unwrap();
        assert!(pixel(&b, 2, 5)[0] > 200, "the red half is drawn");
        assert_eq!(pixel(&b, 8, 5), BACKGROUND, "the blue half isn't");
        assert_eq!(
            pixel(&b, 12, 5),
            BACKGROUND,
            "mirrored: left is the blue half"
        );
        assert!(pixel(&b, 18, 5)[0] > 200, "mirrored: red on the right");
    }

    #[test]
    fn transparent_bakes_leave_empty_space_clear() {
        let f = fake();
        let mut s = scene();
        s.objects.push(object(1, 2, 0.5, 0.5));
        let b = bake_transparent(&s, &f, &f, BakeOptions { pixels_per_cell: 4 }).unwrap();
        assert_eq!(pixel(&b, 2, 2)[3], 255, "the object is opaque");
        assert_eq!(pixel(&b, 14, 6), [0, 0, 0, 0], "nothing else is drawn");
    }

    #[test]
    fn masks_are_recolored_and_missing_assets_reported() {
        let f = fake();
        let mut s = scene();
        let mut colored = object(1, 2, 0.5, 0.5);
        colored.appearance.mask_color = Color::from_hex("#00ff00");
        s.objects.push(colored);
        s.objects.push(object(2, 9, 2.5, 0.5));
        s.objects.push(object(3, 9, 3.5, 0.5));
        let b = bake(&s, &f, &f, BakeOptions { pixels_per_cell: 4 }).unwrap();
        let p = pixel(&b, 2, 2);
        assert_eq!((p[0], p[2]), (0, 0));
        assert!(
            (120..=136).contains(&p[1]),
            "green with the red's shading: {p:?}"
        );
        assert_eq!(b.missing, [hash(9)], "reported once");
        assert_eq!(
            f.decodes.load(Ordering::Relaxed),
            2,
            "each asset decoded once"
        );
    }

    #[test]
    fn terrain_blends_its_slots_by_weight() {
        let f = fake();
        let mut s = scene();
        let mut t = Terrain::with_slots(s.size, 2);
        t.slots[0] = Some(hash(1));
        t.slots[1] = Some(hash(2));
        // Slot 1 (the dark red pixel) on the right half.
        for y in 0..t.height {
            for x in t.width / 2 + 1..t.width {
                let i = t.index(x, y);
                t.sample_mut(i).copy_from_slice(&[0, 255]);
            }
        }
        s.terrain = Some(t);
        let b = bake(
            &s,
            &f,
            &f,
            BakeOptions {
                pixels_per_cell: 10,
            },
        )
        .unwrap();
        assert!(pixel(&b, 1, 5)[0] > 200, "slot 0 texture on the left");
        let right = pixel(&b, 35, 5);
        assert!(
            (120..=136).contains(&right[0]) && right[2] < 10,
            "slot 1 on the right: {right:?}"
        );
    }

    #[test]
    fn walls_with_a_style_are_drawn_above_objects_with_their_door_gaps() {
        use mapsloth_domain::{
            door::{Door, DoorKind, DoorState},
            id::{DoorId, WallId},
            wall::{Blocking, Wall},
        };
        let f = fake();
        let mut s = scene();
        // A 2 × 2 px red-and-blue object right under the wall.
        s.objects.push(object(1, 2, 0.5, 1.0));
        s.walls.push(Wall {
            id: WallId(1),
            points: vec![Point::new(0.0, 1.0), Point::new(4.0, 1.0)],
            blocks: Blocking::WALL,
            levels: Vec::new(),
            style: Some(hash(1)),
            thickness: None,
            opaque: Opaque::default(),
        });
        s.doors.push(Door {
            id: DoorId(1),
            wall: WallId(1),
            segment: 0,
            span: (0.5, 0.75),
            kind: DoorKind::Door,
            state: DoorState::Closed,
            opaque: Opaque::default(),
        });
        let b = bake(
            &s,
            &f,
            &f,
            BakeOptions {
                pixels_per_cell: 10,
            },
        )
        .unwrap();
        // The object has no blue; the wall texture does.
        let on_wall = pixel(&b, 5, 10);
        assert!(on_wall[2] > 50, "the wall covers the object: {on_wall:?}");
        assert_eq!(pixel(&b, 25, 10), BACKGROUND, "the door gap stays open");
        assert_ne!(pixel(&b, 35, 10), BACKGROUND, "wall again after the door");
        assert_eq!(pixel(&b, 25, 2), BACKGROUND, "nothing beside the wall");
    }

    #[test]
    fn layers_are_drawn_in_order_with_fills_on_any_layer() {
        use mapsloth_domain::{fill::Fill, id::FillId};
        let f = fake();
        let mut s = scene();
        s.layers
            .push(Layer::new(LayerId(3), "Roofs", LayerKind::Overhead));
        // A mask-red object below, a red-and-blue roof fill above it.
        s.objects.push(object(1, 2, 1.0, 1.0));
        s.fills.push(Fill {
            id: FillId(1),
            layer: LayerId(3),
            polygon: vec![
                Point::new(0.0, 0.0),
                Point::new(2.0, 0.0),
                Point::new(2.0, 2.0),
                Point::new(0.0, 2.0),
            ],
            texture: hash(1),
            scale: 1.0,
            tint: None,
            opaque: Opaque::default(),
        });
        let b = bake(
            &s,
            &f,
            &f,
            BakeOptions {
                pixels_per_cell: 10,
            },
        )
        .unwrap();
        let p = pixel(&b, 12, 10);
        assert!(
            p[2] > 200 || p[0] > 200,
            "the roof covers the object: {p:?}"
        );
        assert_ne!(p, [128, 0, 0, 255]);
        s.layers[2].visible = false;
        let b = bake(
            &s,
            &f,
            &f,
            BakeOptions {
                pixels_per_cell: 10,
            },
        )
        .unwrap();
        assert_eq!(pixel(&b, 12, 10)[2], 0, "hidden roofs show the object");
    }

    #[test]
    fn split_bakes_put_overhead_art_into_a_transparent_foreground() {
        let f = fake();
        let mut s = scene();
        s.layers
            .push(Layer::new(LayerId(3), "Overhead", LayerKind::Overhead));
        s.objects.push(object(1, 2, 0.5, 0.5));
        let mut roof = object(2, 2, 2.5, 0.5);
        roof.layer = LayerId(3);
        s.objects.push(roof);
        let options = BakeOptions {
            pixels_per_cell: 10,
        };
        let levels = bake_levels_split(&s, &f, &f, options).unwrap();
        let (back, front) = (&levels[0].baked, levels[0].foreground.as_ref().unwrap());
        assert_ne!(
            pixel(back, 5, 5),
            BACKGROUND,
            "the object is in the background"
        );
        assert_eq!(pixel(back, 25, 5), BACKGROUND, "the roof is not");
        assert_eq!(pixel(front, 25, 5)[3], 255, "the roof is in the foreground");
        assert_eq!(pixel(front, 5, 5)[3], 0, "transparent elsewhere");
        // A level above another is transparent where nothing is drawn; the
        // lowest one (the base) is opaque.
        s.level.elevation = 10.0;
        s.objects.pop();
        s.other_levels.push(Level {
            info: LevelInfo {
                id: LevelId(7),
                name: "Ground".into(),
                elevation: 0.0,
                height: 10.0,
            },
            layers: s.layers.clone(),
            objects: Vec::new(),
            fills: Vec::new(),
            terrain: None,
            fluids: Vec::new(),
            paths: Vec::new(),
            opaque: Opaque::default(),
        });
        s.level_index = 1;
        let levels = bake_levels_split(&s, &f, &f, options).unwrap();
        assert_eq!(pixel(&levels[0].baked, 35, 15), BACKGROUND, "the base");
        assert_eq!(pixel(&levels[1].baked, 35, 15)[3], 0, "the level above");
        assert!(levels[1].foreground.is_none(), "nothing overhead");
    }

    #[test]
    fn paths_follow_their_line_with_soft_edges() {
        let f = fake();
        let mut s = scene();
        s.paths.push(Path {
            id: PathId(1),
            points: vec![Point::new(0.0, 1.0), Point::new(4.0, 1.0)],
            width: 1.0,
            texture: hash(1),
            closed: false,
            smooth: false,
            fade: 0.5,
            opaque: Opaque::default(),
        });
        let b = bake(
            &s,
            &f,
            &f,
            BakeOptions {
                pixels_per_cell: 10,
            },
        )
        .unwrap();
        let middle = pixel(&b, 2, 10);
        assert!(
            middle[0] > 200,
            "left half of the texture is red: {middle:?}"
        );
        assert_eq!(pixel(&b, 2, 2), BACKGROUND, "outside the path");
        let edge = pixel(&b, 2, 14);
        assert!(edge[0] < middle[0], "faded edge: {edge:?}");
    }

    #[test]
    fn liquids_are_baked_inside_their_outline() {
        let f = fake();
        let mut s = scene();
        s.fluids.push(Fluid {
            id: FluidId(1),
            kind: FluidKind::Water,
            polygon: vec![
                Point::new(0.0, 0.0),
                Point::new(2.0, 0.0),
                Point::new(2.0, 2.0),
                Point::new(0.0, 2.0),
            ],
            holes: Vec::new(),
            depth: 1.0,
            flow: None,
            gameplay: Vec::new(),
            opaque: Opaque::default(),
        });
        let b = bake(
            &s,
            &f,
            &f,
            BakeOptions {
                pixels_per_cell: 10,
            },
        )
        .unwrap();
        let inside = pixel(&b, 10, 10);
        assert!(inside[2] > inside[0] + 40, "blue water: {inside:?}");
        assert_eq!(pixel(&b, 35, 10), BACKGROUND, "dry land untouched");
    }

    #[test]
    fn the_base_slot_shows_through_a_see_through_slot() {
        let f = fake();
        let mut s = scene();
        let mut t = Terrain::with_slots(s.size, 2);
        t.slots[0] = Some(hash(2));
        t.slots[1] = Some(hash(3));
        for i in 0..(t.width * t.height) as usize {
            t.sample_mut(i).copy_from_slice(&[0, 255]);
        }
        s.terrain = Some(t);
        let b = bake(
            &s,
            &f,
            &f,
            BakeOptions {
                pixels_per_cell: 30,
            },
        )
        .unwrap();
        assert!(pixel(&b, 2, 15)[1] > 200, "the painted slot (green)");
        let gap = pixel(&b, 15, 15);
        assert!(
            gap[0] > 100 && gap[1] < 50,
            "the base (dark red) in its gap: {gap:?}"
        );
    }

    #[test]
    fn a_colour_slot_paints_its_colour() {
        let f = fake();
        let mut s = scene();
        let mut t = Terrain::with_slots(s.size, 2);
        t.slots[0] = Some(hash(2));
        t.colors[1] = Some(Color::rgb(0, 0, 255));
        // The first cell (and a bit) in the colour.
        for y in 0..=5 {
            for x in 0..=5 {
                let i = t.index(x, y);
                t.sample_mut(i).copy_from_slice(&[0, 255]);
            }
        }
        s.terrain = Some(t);
        let b = bake(&s, &f, &f, BakeOptions { pixels_per_cell: 4 }).unwrap();
        let p = pixel(&b, 1, 1);
        assert!(
            p[2] > 200 && p[0] < 50,
            "blue where the colour slot is: {p:?}"
        );
        assert!(pixel(&b, 12, 6)[0] > 100, "the base elsewhere");
    }

    #[test]
    fn tinted_red_mask_textures_take_the_tint() {
        let f = fake();
        let mut s = scene();
        // Asset 1 is red on the left: a red mask, as colorable patterns are.
        s.fills.push(Fill {
            id: FillId(1),
            layer: LayerId(1),
            polygon: vec![
                Point::new(0.0, 0.0),
                Point::new(2.0, 0.0),
                Point::new(2.0, 2.0),
                Point::new(0.0, 2.0),
            ],
            texture: hash(1),
            scale: 1.0,
            tint: Some(Color::rgb(0, 0, 255)),
            opaque: Opaque::default(),
        });
        let b = bake(
            &s,
            &f,
            &f,
            BakeOptions {
                pixels_per_cell: 10,
            },
        )
        .unwrap();
        let p = pixel(&b, 2, 5);
        assert!(p[2] > 200 && p[0] < 50, "blue, not black: {p:?}");
    }

    #[test]
    fn fills_tile_their_texture_inside_the_polygon() {
        let f = fake();
        let mut s = scene();
        s.fills.push(Fill {
            id: FillId(1),
            layer: LayerId(1),
            polygon: vec![
                Point::new(0.0, 0.0),
                Point::new(2.0, 0.0),
                Point::new(2.0, 2.0),
                Point::new(0.0, 2.0),
            ],
            texture: hash(1),
            scale: 1.0,
            tint: None,
            opaque: Opaque::default(),
        });
        let b = bake(
            &s,
            &f,
            &f,
            BakeOptions {
                pixels_per_cell: 10,
            },
        )
        .unwrap();
        assert!(pixel(&b, 1, 5)[0] > 200, "first tile, left half red");
        assert!(pixel(&b, 11, 5)[0] > 200, "second tile repeats");
        assert!(pixel(&b, 8, 5)[2] > 200, "right half blue");
        assert_eq!(pixel(&b, 25, 5), BACKGROUND, "outside the polygon");
    }
}
