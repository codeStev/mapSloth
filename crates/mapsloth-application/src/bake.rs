//! Use case: baking the map into one image (for exports, ADR-0027). Pure
//! CPU compositing, so it runs anywhere (no GPU or window needed) and can
//! be tested: floor fills, then objects bottom to top, with rotation,
//! scale, mirroring, tint, recolored masks and layer opacity.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt,
    sync::Arc,
};

use mapsloth_domain::{
    color::{Appearance, Color},
    command::{Command, SwitchLevelCommand},
    door::{Door, DoorKind, DoorState},
    fill::Fill,
    fluid::FluidKind,
    geometry::{Point, polygon_contains, rotate},
    id::{LayerId, LevelId},
    level::{Level, LevelInfo, on_level},
    path::Path,
    scene::{ContentHash, Layer, PLACEHOLDER_SIZE, PlacedObject, Scene},
    terrain::Terrain,
    wall::Wall,
};

use crate::{
    art,
    fluids::{self, FluidField},
    layers, levels,
    paths::{self, StripVertex},
    ports::{ASSET_PIXELS_PER_CELL, AssetImages, AssetLibrary, AssetLookup, DecodedImage},
    progress::{Cancelled, Progress},
    terrain,
    tiles::{self, Tile, TileImage},
    walls::{self, WallArt},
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
    /// The user stopped it.
    Cancelled,
}

impl From<Cancelled> for BakeError {
    fn from(_: Cancelled) -> Self {
        Self::Cancelled
    }
}

impl fmt::Display for BakeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge { width, height } => write!(
                f,
                "the image would be {width} × {height} px (at most {MAX_SIDE} per side); lower the resolution"
            ),
            Self::Empty => write!(f, "the map has no area"),
            Self::Cancelled => Cancelled.fmt(f),
        }
    }
}

impl std::error::Error for BakeError {}

/// An RGBA canvas with straight alpha.
struct Canvas {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    /// Where the canvas's corner lies in the whole map (cells): an area
    /// bake ([`bake_area`]) moves the map, but tiled textures keep the
    /// whole map's pattern.
    origin: Point,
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
            origin: Point::default(),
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
    wall_ends: std::cell::RefCell<HashMap<ContentHash, Option<ContentHash>>>,
}

impl<'a> LibraryLookup<'a> {
    /// Looks assets up in `library`.
    pub fn new(library: &'a dyn AssetLibrary) -> Self {
        Self {
            library,
            cache: Default::default(),
            wall_ends: Default::default(),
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

    fn wall_end(&self, hash: &ContentHash) -> Option<ContentHash> {
        let find = || self.library.wall_end(hash).ok().flatten();
        let mut ends = self.wall_ends.borrow_mut();
        ends.entry(hash.clone()).or_insert_with(find).clone()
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
    bake_stack(scene, ids, assets, images, options).map(Some)
}

/// Bakes the current level over those it looks down on, as the editor
/// shows them.
pub fn bake_from_above(
    scene: &Scene,
    assets: &dyn AssetLookup,
    images: &dyn AssetImages,
    options: BakeOptions,
) -> Result<Baked, BakeError> {
    let mut ids = levels_below(scene);
    ids.push(scene.level.id);
    bake_stack(scene, ids, assets, images, options)
}

/// Bakes the levels `ids` into one image on the map's background, each
/// over the one before.
fn bake_stack(
    scene: &Scene,
    ids: Vec<LevelId>,
    assets: &dyn AssetLookup,
    images: &dyn AssetImages,
    options: BakeOptions,
) -> Result<Baked, BakeError> {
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

/// Bakes every level, bottom first; `progress` hears of each before.
pub fn bake_levels(
    scene: &Scene,
    assets: &dyn AssetLookup,
    images: &dyn AssetImages,
    options: BakeOptions,
    progress: &mut Progress<'_>,
) -> Result<Vec<LevelBake>, BakeError> {
    let ids: Vec<LevelId> = scene.levels().iter().map(|l| l.id).collect();
    let count = ids.len();
    ids.into_iter()
        .filter_map(|id| level_view(scene, id))
        .enumerate()
        .map(|(done, view)| {
            progress(done, count)?;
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
/// levels opaque; foregrounds are always transparent. `progress` hears of
/// each level before.
pub fn bake_levels_split(
    scene: &Scene,
    assets: &dyn AssetLookup,
    images: &dyn AssetImages,
    options: BakeOptions,
    progress: &mut Progress<'_>,
) -> Result<Vec<LevelBake>, BakeError> {
    let ids: Vec<LevelId> = scene.levels().iter().map(|l| l.id).collect();
    let count = ids.len();
    ids.into_iter()
        .filter_map(|id| level_view(scene, id))
        .enumerate()
        .map(|(done, view)| {
            progress(done, count)?;
            // The lowest level on each side of the ground is opaque; the
            // others are see-through where nothing is drawn (ADR-0052).
            let base = levels::is_base(&scene.levels(), &view.level);
            let background = if base { BACKGROUND } else { [0, 0, 0, 0] };
            let baked = bake_on(
                &view,
                assets,
                images,
                options,
                background,
                Part::Below,
                Point::default(),
            )?;
            let foreground = if has_overhead_art(&view) {
                Some(bake_on(
                    &view,
                    assets,
                    images,
                    options,
                    [0, 0, 0, 0],
                    Part::Above,
                    Point::default(),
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

/// The levels an export bakes, bottom first (as [`bake_levels`] and
/// [`bake_levels_split`] return them), each with whether a split bake gives
/// it a foreground, so exporters can name their files before baking. For
/// VTTs with `tiles`, objects that go as tiles don't count (ADR-0084).
pub fn export_levels(scene: &Scene, tiles: bool) -> Vec<(LevelInfo, bool)> {
    let stripped;
    let scene = if tiles {
        stripped = tiles::without(scene);
        &stripped
    } else {
        scene
    };
    let ids: Vec<LevelId> = scene.levels().iter().map(|l| l.id).collect();
    ids.into_iter()
        .filter_map(|id| level_view(scene, id))
        .map(|view| {
            let foreground = has_overhead_art(&view);
            (view.level, foreground)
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
                || scene.paths_on(Some(l.id)).next().is_some()
                || scene.fluids_on(Some(l.id)).next().is_some()
        })
}

/// A door's image, for exporters that draw doors themselves (ADR-0066).
#[derive(Debug, Clone, PartialEq)]
pub struct DoorImage {
    /// The image's asset.
    pub asset: ContentHash,
    /// The image at (about) the export's pixels per cell.
    pub image: DecodedImage,
    /// Its pixels per grid cell (smaller than the export's if the asset's
    /// own image is).
    pub pixels_per_cell: f64,
}

/// Whether an exporter that animates doors draws `door` itself: doors and
/// secret doors with an image, not broken (a VTT's windows are walls, not
/// doors; a broken door is drawn in, ADR-0070).
pub fn animated(door: &Door) -> bool {
    door.art.is_some() && door.kind != DoorKind::Window && door.state != DoorState::Broken
}

/// What an exporter's VTT draws itself instead of the baked images.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DrawnByVtt {
    /// Door images, animated (ADR-0066).
    pub doors: bool,
    /// Objects on tile layers, as tiles (ADR-0084).
    pub tiles: bool,
}

/// What an export sends apart from the baked images.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SeparateArt {
    /// The images of the doors the VTT draws.
    pub doors: Vec<DoorImage>,
    /// The objects that go as tiles.
    pub tiles: Vec<Tile>,
    /// Their images, one per asset and look.
    pub tile_images: Vec<TileImage>,
}

/// Bakes `scene`'s levels for an export (split for exporters drawing roofs
/// above tokens). What the VTT draws itself (`drawn`) is left out of the
/// images and comes separately: door images, tiles and their images.
/// `progress` hears of each level before.
pub fn for_export(
    scene: &Scene,
    assets: &dyn AssetLookup,
    images: &dyn AssetImages,
    options: BakeOptions,
    split: bool,
    drawn: DrawnByVtt,
    progress: &mut Progress<'_>,
) -> Result<(Vec<LevelBake>, SeparateArt), BakeError> {
    let bake = if split {
        bake_levels_split
    } else {
        bake_levels
    };
    let ppc = f64::from(options.pixels_per_cell.max(1));
    let mut separate = SeparateArt::default();
    let mut without = if drawn.tiles {
        let (without, tiles, tile_images) = tiles::split_off(scene, assets, images, ppc);
        separate.tiles = tiles;
        separate.tile_images = tile_images;
        without
    } else {
        scene.clone()
    };
    if drawn.doors {
        let mut wanted: Vec<ContentHash> = Vec::new();
        // Doors are map-wide (ADR-0032): one list for every level.
        for door in &mut without.doors {
            if animated(door)
                && let Some(art) = door.art.take()
                && !wanted.contains(&art)
            {
                wanted.push(art);
            }
        }
        separate.doors = wanted
            .into_iter()
            .filter_map(|asset| {
                let base = assets.base_size(&asset);
                let side = (base.x.max(base.y) * ppc).ceil().clamp(8.0, 8192.0) as u32;
                let image = images.decode(&asset, side).ok()?;
                let pixels_per_cell = f64::from(image.width) / base.x.max(1e-6);
                Some(DoorImage {
                    asset,
                    image,
                    pixels_per_cell,
                })
            })
            .collect();
    }
    Ok((bake(&without, assets, images, options, progress)?, separate))
}

/// Bakes `scene` at `options.pixels_per_cell`.
pub fn bake(
    scene: &Scene,
    assets: &dyn AssetLookup,
    images: &dyn AssetImages,
    options: BakeOptions,
) -> Result<Baked, BakeError> {
    bake_on(
        scene,
        assets,
        images,
        options,
        BACKGROUND,
        Part::All,
        Point::default(),
    )
}

/// Bakes `scene`, a part of a larger map whose corner lay at `origin`
/// (cells) in it, so tiled textures continue the larger map's pattern.
fn bake_part_of(
    scene: &Scene,
    assets: &dyn AssetLookup,
    images: &dyn AssetImages,
    options: BakeOptions,
    origin: Point,
    transparent: bool,
) -> Result<Baked, BakeError> {
    let background = if transparent {
        [0, 0, 0, 0]
    } else {
        BACKGROUND
    };
    bake_on(
        scene,
        assets,
        images,
        options,
        background,
        Part::All,
        origin,
    )
}

/// Bakes `scene` onto a transparent image (previews such as prefabs).
pub fn bake_transparent(
    scene: &Scene,
    assets: &dyn AssetLookup,
    images: &dyn AssetImages,
    options: BakeOptions,
) -> Result<Baked, BakeError> {
    bake_on(
        scene,
        assets,
        images,
        options,
        [0, 0, 0, 0],
        Part::All,
        Point::default(),
    )
}

fn bake_on(
    scene: &Scene,
    assets: &dyn AssetLookup,
    images: &dyn AssetImages,
    options: BakeOptions,
    background: [u8; 4],
    part: Part,
    origin: Point,
) -> Result<Baked, BakeError> {
    let ppc = options.pixels_per_cell.max(1) as f64;
    let mut canvas = Canvas::for_map(scene.size, ppc, background)?;
    canvas.origin = origin;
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
        draw_terrain(canvas, terrain, assets, images, ppc, Splat::Ground);
    }
    // Layer by layer (ADR-0043): each its fills, its paths and liquids
    // (ADR-0123), then its objects with its paint (ADR-0056).
    let plan = layers::draw_plan(scene);
    let walls = walls::level_art(scene, assets);
    // Door and portal images go with the wall art (ADR-0066).
    let art = art::placed(scene, assets, true, None);
    let draw_wall_art = |canvas: &mut Canvas, images: &mut Images| {
        draw_wall_shadows(canvas, &walls, ppc);
        for piece in &walls {
            draw_strip(
                canvas,
                &piece.path,
                &piece.strip(),
                assets,
                images,
                ppc,
                1.0,
            );
        }
        for object in walls.iter().flat_map(|w| &w.ends).chain(&art) {
            draw_object(canvas, object, assets, images, ppc, 1.0);
        }
    };
    let draw_layer = |canvas: &mut Canvas, images: &mut Images, layer: &Layer| {
        if !layer.visible {
            return;
        }
        let opacity = layer.opacity as f32;
        for fill in scene.fills.iter().filter(|f| f.layer == layer.id) {
            draw_fill(canvas, fill, assets, images, ppc, opacity);
        }
        draw_ground_art(canvas, scene, Some(layer.id), assets, images, ppc, opacity);
        // Paint sheets in the object order: each right after the objects below it.
        let sheets = terrain::sheets(scene, layer.id);
        let mut sheets = sheets.iter().peekable();
        let objects = scene.objects.iter().filter(|o| o.layer == layer.id);
        for (drawn, object) in std::iter::once(None).chain(objects.map(Some)).enumerate() {
            if let Some(object) = object {
                draw_object(canvas, object, assets, images, ppc, opacity);
            }
            while let Some((_, sheet)) = sheets.next_if(|(at, _)| *at <= drawn) {
                let paint = Splat::Paint(opacity);
                draw_terrain(canvas, &sheet.terrain, assets, images, ppc, paint);
            }
        }
    };
    if below {
        for layer in &scene.layers[..plan.ground] {
            draw_layer(canvas, images, layer);
        }
        draw_ground_art(canvas, scene, None, assets, images, ppc, 1.0);
    }
    for (i, layer) in scene.layers.iter().enumerate().skip(plan.ground) {
        if i == plan.walls_before && below {
            draw_wall_art(canvas, images);
        }
        // Below the first Overhead/GM layer: the background part.
        if (i < plan.walls_before && below) || (i >= plan.walls_before && above) {
            draw_layer(canvas, images, layer);
        }
    }
    if plan.walls_before >= scene.layers.len() && below {
        draw_wall_art(canvas, images);
    }
}

/// Which splat map is drawn.
#[derive(Clone, Copy)]
enum Splat {
    /// The ground terrain: the base slot shows through see-through textures.
    Ground,
    /// A layer's paint at the layer's opacity: only what was painted shows.
    Paint(f32),
}

/// Blends the splat map's slot textures by their weights over the map.
fn draw_terrain(
    canvas: &mut Canvas,
    t: &Terrain,
    assets: &dyn AssetLookup,
    images: &mut Images,
    ppc: f64,
    splat: Splat,
) {
    let (show_base, opacity) = match splat {
        Splat::Ground => (1.0f32, 1.0f32),
        Splat::Paint(opacity) => (0.0, opacity),
    };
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
    let origin = canvas.origin;
    for y in 0..canvas.height {
        for x in 0..canvas.width {
            let world = Point::new((x as f64 + 0.5) / ppc, (y as f64 + 0.5) / ppc);
            terrain::weights_into(t, world, &mut weights);
            // Textures tile from the whole map's corner.
            let in_map = Point::new(world.x + origin.x, world.y + origin.y);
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
                    (Some(slot), _) => at(slot, in_map),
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
                sum[k] = (sum[k] + base[k] * through * show_base) * opacity;
            }
            if sum[3] > 0.0 {
                canvas.blend(x, y, sum);
            }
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
    opacity: f32,
) {
    draw_strip(
        canvas,
        path,
        &paths::strip(path),
        assets,
        images,
        ppc,
        opacity,
    );
}

/// The paths, then the liquids, on `layer` (`None`: the ground).
fn draw_ground_art(
    canvas: &mut Canvas,
    scene: &Scene,
    layer: Option<LayerId>,
    assets: &dyn AssetLookup,
    images: &mut Images,
    ppc: f64,
    opacity: f32,
) {
    for path in scene.paths_on(layer) {
        draw_path(canvas, path, assets, images, ppc, opacity);
    }
    draw_fluids(canvas, scene, layer, ppc, opacity);
}

/// Draws `strip` (triangles) with `path`'s texture, width and fade.
fn draw_strip(
    canvas: &mut Canvas,
    path: &Path,
    strip: &[StripVertex],
    assets: &dyn AssetLookup,
    images: &mut Images,
    ppc: f64,
    opacity: f32,
) {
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
    for_each_pixel(canvas, strip, ppc, |canvas, at, along, across| {
        let alpha = opacity * edge_fade(across, fade);
        let u = (along / tile).rem_euclid(1.0);
        let color = sample(&texture, u, across, true);
        canvas.blend(at.0, at.1, color.map(|c| c * alpha));
    });
}

/// How much of a strip shows at `across` (0 to 1) when it fades out over
/// `fade` of its half width.
fn edge_fade(across: f64, fade: f32) -> f32 {
    smoothstep(0.0, fade, (across.min(1.0 - across) * 2.0) as f32)
}

/// The walls' soft shadows (ADR-0133). Where several fall on a pixel, the
/// darkest counts: joined walls cast one shadow.
fn draw_wall_shadows(canvas: &mut Canvas, walls: &[WallArt], ppc: f64) {
    let mut dark: BTreeMap<(u32, u32), f32> = BTreeMap::new();
    for piece in walls {
        let fade = piece.shadow_fade() as f32;
        // Triangle by triangle: a wall's shadow may fall on its own.
        for triangle in piece.shadow_strip().chunks(3) {
            for_each_pixel(canvas, triangle, ppc, |_, at, _, across| {
                let alpha = walls::SHADOW * edge_fade(across, fade);
                let darkest = dark.entry(at).or_default();
                *darkest = darkest.max(alpha);
            });
        }
    }
    for ((x, y), alpha) in dark {
        canvas.blend(x, y, [0.0, 0.0, 0.0, alpha]);
    }
}

/// Calls `draw` for every pixel `strip` (triangles) covers, with where it
/// is along and across the strip; once where triangles meet.
fn for_each_pixel(
    canvas: &mut Canvas,
    strip: &[StripVertex],
    ppc: f64,
    mut draw: impl FnMut(&mut Canvas, (u32, u32), f64, f64),
) {
    let mut drawn = HashSet::new();
    let edge = |a: Point, b: Point, p: Point| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
    let pixels = |low: f64, high: f64, end: u32| {
        let low = (low * ppc).floor().max(0.0) as u32;
        low..(high * ppc).ceil().min(f64::from(end)).max(0.0) as u32
    };
    for t in strip.as_chunks::<3>().0 {
        let [a, b, c] = [t[0].position, t[1].position, t[2].position];
        let area = edge(a, b, c);
        if area.abs() < 1e-12 {
            continue;
        }
        let xs = pixels(a.x.min(b.x).min(c.x), a.x.max(b.x).max(c.x), canvas.width);
        for y in pixels(a.y.min(b.y).min(c.y), a.y.max(b.y).max(c.y), canvas.height) {
            for x in xs.clone() {
                let p = Point::new((x as f64 + 0.5) / ppc, (y as f64 + 0.5) / ppc);
                let (wa, wb) = (edge(b, c, p) / area, edge(c, a, p) / area);
                let wc = 1.0 - wa - wb;
                if wa < -1e-9 || wb < -1e-9 || wc < -1e-9 || !drawn.insert((x, y)) {
                    continue;
                }
                let along = wa * t[0].along + wb * t[1].along + wc * t[2].along;
                let across = wa * t[0].across + wb * t[1].across + wc * t[2].across;
                draw(canvas, (x, y), along, across.clamp(0.0, 1.0));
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
fn draw_fluids(canvas: &mut Canvas, scene: &Scene, layer: Option<LayerId>, ppc: f64, opacity: f32) {
    if scene.fluids_on(layer).next().is_none() {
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
                .fluids_on(layer)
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
                let a = cover * opacity * if i == 1 { 1.0 } else { 0.88 };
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
    let tinted = is_tinted(tint);
    let light = 1.0 - fill.shade.clamp(0.0, 1.0) as f32;
    let (sin, cos) = fill.rotation.to_radians().sin_cos();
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
                let (tx, ty) = (wx + canvas.origin.x, wy + canvas.origin.y);
                // Turned back into the texture's own directions.
                let (tx, ty) = (tx * cos + ty * sin, ty * cos - tx * sin);
                let mut c = sample(&texture, tx / tile.x, ty / tile.y, true);
                if tinted {
                    c = shading(c);
                }
                let k = tint[3] * opacity;
                canvas.blend(
                    x,
                    y,
                    [
                        c[0] * tint[0] * light * k,
                        c[1] * tint[1] * light * k,
                        c[2] * tint[2] * light * k,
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
    let tinted = is_tinted(tint);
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
            if tinted {
                c = shading(c);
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

/// `image` (straight alpha) as an object with `appearance` is drawn: the
/// mask colour on its pure-red parts (shading kept), then the tint (on
/// the image's shading only), like the bake does. For previews of new objects; colorability is the
/// caller's to check (`appearance` already filtered).
pub fn with_appearance(image: &DecodedImage, appearance: &Appearance) -> DecodedImage {
    if *appearance == Appearance::default() {
        return image.clone();
    }
    let tint = appearance.tint.map_or([1.0; 4], unit);
    let mask = appearance.mask_color.map(unit);
    let mut rgba = image.rgba.clone();
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = f32::from(px[3]) / 255.0;
        // Premultiplied, as `recolor` works.
        let mut c = [
            f32::from(px[0]) / 255.0 * a,
            f32::from(px[1]) / 255.0 * a,
            f32::from(px[2]) / 255.0 * a,
            a,
        ];
        if let Some(m) = mask {
            c = recolor(c, m);
        }
        if is_tinted(tint) {
            c = shading(c);
        }
        let k = tint[3];
        let out = [
            c[0] * tint[0] * k,
            c[1] * tint[1] * k,
            c[2] * tint[2] * k,
            c[3] * k,
        ];
        let alpha = out[3];
        for i in 0..3 {
            let straight = if alpha > 0.0 { out[i] / alpha } else { 0.0 };
            px[i] = (straight.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
        px[3] = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    }
    DecodedImage {
        width: image.width,
        height: image.height,
        rgba,
    }
}

/// Whether `tint` (straight alpha) colours what it is on: tinted,
/// colorable textures are shading only, like in the editor. A white one
/// only fades (the editor tests the premultiplied colour against its
/// alpha, the same thing).
fn is_tinted(tint: [f32; 4]) -> bool {
    tint[..3].iter().any(|c| (c - 1.0).abs() > f32::EPSILON)
}

/// A sample's shading: its brightest channel as grey, so grey textures
/// and red ones (Dungeondraft's colorable patterns) alike take a tint's
/// colour instead of mixing with their own.
fn shading(c: [f32; 4]) -> [f32; 4] {
    let shade = c[0].max(c[1]).max(c[2]);
    [shade, shade, shade, c[3]]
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
mod area;

pub use area::{bake_area, bake_area_transparent, crop, framed};

#[cfg(test)]
mod tests;
