//! Baking the map parts of printed pages (ADR-0091): each part only its
//! area (`bake::bake_area`), from a clean player copy of its level, at the
//! print resolution (one cell is one inch, so pixels per cell = dpi), with
//! the grid drawn on and turned as placed. Print writers ask for one part
//! at a time, so memory stays at one part.

use std::{cell::RefCell, collections::HashMap};

use mapsloth_domain::{
    geometry::Point,
    id::LevelId,
    scene::{ContentHash, GridKind, LayerKind, Scene},
};

use super::model::MapImage;
use crate::{
    bake::{BakeError, BakeOptions, bake_area_transparent, level_view},
    hex,
    ports::{AssetImages, AssetLookup, DecodedImage},
};

/// Why a map part couldn't be baked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PartError {
    /// No level was given for this key.
    UnknownLevel(usize),
    /// Baking failed.
    Bake(BakeError),
}

impl std::fmt::Display for PartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PartError::UnknownLevel(key) => write!(f, "no level {key} to print"),
            PartError::Bake(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for PartError {}

/// Gives the pixels of a page's map parts.
pub trait PageImages {
    /// The pixels of `map`, already turned as it is placed: they fill its
    /// `rect`.
    fn image(&self, map: &MapImage) -> Result<DecodedImage, PartError>;
}

/// The grid on paper: dark grey, 0.3 mm.
const GRID_RGBA: [u8; 4] = [40, 40, 40, 255];
const GRID_WIDTH_MM: f64 = 0.3;

/// `scene` as players see level `level` on paper: that level's art,
/// without GM layers (ADR-0091). Notes, darkness and lights aren't baked
/// anyway.
pub fn player_copy(scene: &Scene, level: LevelId) -> Option<Scene> {
    let mut view = level_view(scene, level)?;
    for layer in &mut view.layers {
        if layer.kind == LayerKind::Gm {
            layer.visible = false;
        }
    }
    Some(view)
}

/// Bakes map parts for printing.
pub struct PrintBaker<'a> {
    levels: HashMap<usize, Scene>,
    assets: &'a dyn AssetLookup,
    images: &'a dyn AssetImages,
    dpi: u32,
    grid: bool,
    missing: RefCell<Vec<ContentHash>>,
}

impl<'a> PrintBaker<'a> {
    /// A baker at `dpi` (pixels per inch, so per cell), drawing the grid
    /// when `grid`.
    pub fn new(
        assets: &'a dyn AssetLookup,
        images: &'a dyn AssetImages,
        dpi: u32,
        grid: bool,
    ) -> Self {
        Self {
            levels: HashMap::new(),
            assets,
            images,
            dpi: dpi.max(1),
            grid,
            missing: RefCell::new(Vec::new()),
        }
    }

    /// The level that map parts with `key` come from (see
    /// [`player_copy`]).
    pub fn add_level(&mut self, key: usize, scene: Scene) {
        self.levels.insert(key, scene);
    }

    /// Assets that couldn't be decoded and were left out so far.
    pub fn missing(&self) -> Vec<ContentHash> {
        self.missing.borrow().clone()
    }
}

impl PageImages for PrintBaker<'_> {
    fn image(&self, map: &MapImage) -> Result<DecodedImage, PartError> {
        let scene = self
            .levels
            .get(&map.level)
            .ok_or(PartError::UnknownLevel(map.level))?;
        let c = map.cells;
        let area = [c.x, c.y, c.w, c.h];
        let options = BakeOptions {
            pixels_per_cell: self.dpi,
        };
        let baked = bake_area_transparent(scene, self.assets, self.images, area, options)
            .map_err(PartError::Bake)?;
        {
            let mut missing = self.missing.borrow_mut();
            for h in baked.missing {
                if !missing.contains(&h) {
                    missing.push(h);
                }
            }
        }
        let mut image = baked.image;
        on_paper(&mut image);
        if self.grid {
            draw_grid(&mut image, scene.grid.kind, Point::new(c.x, c.y), self.dpi);
        }
        Ok(if map.turned {
            turned_clockwise(&image)
        } else {
            image
        })
    }
}

/// `image` laid on white paper: what isn't drawn stays paper-white, and
/// nothing is see-through any more.
fn on_paper(image: &mut DecodedImage) {
    for px in image.rgba.chunks_exact_mut(4) {
        let a = u32::from(px[3]);
        for c in &mut px[..3] {
            *c = ((u32::from(*c) * a + 255 * (255 - a) + 127) / 255) as u8;
        }
        px[3] = 255;
    }
}

/// The cell `p` lies in, as its centre.
fn cell_of(kind: GridKind, p: Point) -> Point {
    match kind {
        GridKind::Square | GridKind::None => Point::new(p.x.floor() + 0.5, p.y.floor() + 0.5),
        _ => hex::nearest_center(kind, p),
    }
}

/// Draws the grid's lines onto `image`, whose top left corner is at
/// `origin` (cells) of the map: a pixel is on a line when a point half a
/// line width away lies in another cell.
fn draw_grid(image: &mut DecodedImage, kind: GridKind, origin: Point, ppc: u32) {
    if kind == GridKind::None {
        return;
    }
    let ppc = f64::from(ppc);
    // At least a pixel wide at low resolutions.
    let half = (GRID_WIDTH_MM / 2.0 / super::paper::MM_PER_CELL).max(0.51 / ppc);
    for y in 0..image.height {
        for x in 0..image.width {
            let p = Point::new(
                origin.x + (f64::from(x) + 0.5) / ppc,
                origin.y + (f64::from(y) + 0.5) / ppc,
            );
            let here = cell_of(kind, p);
            let on_line = [(half, 0.0), (-half, 0.0), (0.0, half), (0.0, -half)]
                .iter()
                .any(|(dx, dy)| cell_of(kind, Point::new(p.x + dx, p.y + dy)) != here);
            if on_line {
                let i = ((y * image.width + x) * 4) as usize;
                image.rgba[i..i + 4].copy_from_slice(&GRID_RGBA);
            }
        }
    }
}

/// `image` turned by 90° clockwise.
fn turned_clockwise(image: &DecodedImage) -> DecodedImage {
    let (w, h) = (image.width, image.height);
    let mut rgba = vec![0u8; image.rgba.len()];
    for y in 0..h {
        for x in 0..w {
            // (x, y) goes to (h − 1 − y, x) in an image h wide.
            let (nx, ny) = (h - 1 - y, x);
            let from = ((y * w + x) * 4) as usize;
            let to = ((ny * h + nx) * 4) as usize;
            rgba[to..to + 4].copy_from_slice(&image.rgba[from..from + 4]);
        }
    }
    DecodedImage {
        width: h,
        height: w,
        rgba,
    }
}

#[cfg(test)]
mod tests {
    use mapsloth_domain::{
        geometry::Point,
        id::{LayerId, SceneId},
        scene::{Grid, Layer},
    };

    use super::*;
    use crate::{
        bake::{bake_transparent, crop},
        ports::{AssetError, NoAssets},
        print::model::CellRect,
    };

    struct NoImages;
    impl AssetImages for NoImages {
        fn decode(&self, h: &ContentHash, _: u32) -> Result<DecodedImage, AssetError> {
            Err(AssetError::UnknownAsset(h.clone()))
        }
    }

    fn scene(kind: GridKind) -> Scene {
        let mut s = Scene::new(
            SceneId(1),
            "t",
            Grid::default(),
            Point::new(6.0, 4.0),
            vec![
                Layer::new(LayerId(1), "Floor", LayerKind::Raster),
                Layer::new(LayerId(2), "Secrets", LayerKind::Gm),
            ],
        );
        s.grid.kind = kind;
        s
    }

    fn map(level: usize, cells: CellRect, turned: bool) -> MapImage {
        MapImage {
            level,
            cells,
            turned,
            rect: Default::default(),
            clip: Default::default(),
        }
    }

    fn px(i: &DecodedImage, x: u32, y: u32) -> [u8; 4] {
        let k = ((y * i.width + x) * 4) as usize;
        i.rgba[k..k + 4].try_into().unwrap()
    }

    #[test]
    fn players_never_see_gm_layers() {
        let s = scene(GridKind::Square);
        let level = s.level.id;
        let copy = player_copy(&s, level).unwrap();
        let gm = copy
            .layers
            .iter()
            .find(|l| l.kind == LayerKind::Gm)
            .unwrap();
        assert!(!gm.visible);
        assert!(
            copy.layers
                .iter()
                .filter(|l| l.kind != LayerKind::Gm)
                .all(|l| l.visible)
        );
    }

    #[test]
    fn square_grid_lines_lie_on_cell_borders() {
        let mut b = PrintBaker::new(&NoAssets, &NoImages, 50, true);
        b.add_level(0, scene(GridKind::Square));
        let cells = CellRect {
            x: 1.0,
            y: 1.0,
            w: 2.0,
            h: 2.0,
        };
        let i = b.image(&map(0, cells, false)).unwrap();
        assert_eq!((i.width, i.height), (100, 100));
        // Borders at 0, 50 and 100 px; the middle of a cell stays clear.
        assert_eq!(px(&i, 0, 25), GRID_RGBA);
        assert_eq!(px(&i, 50, 25), GRID_RGBA);
        assert_eq!(px(&i, 25, 50), GRID_RGBA);
        assert_ne!(px(&i, 25, 25), GRID_RGBA);
        let mut plain = PrintBaker::new(&NoAssets, &NoImages, 50, false);
        plain.add_level(0, scene(GridKind::Square));
        let i = plain.image(&map(0, cells, false)).unwrap();
        assert_ne!(px(&i, 50, 25), GRID_RGBA);
    }

    #[test]
    fn hex_grids_draw_lines_too() {
        let mut b = PrintBaker::new(&NoAssets, &NoImages, 40, true);
        b.add_level(0, scene(GridKind::HexRow));
        let cells = CellRect {
            x: 0.0,
            y: 0.0,
            w: 4.0,
            h: 3.0,
        };
        let i = b.image(&map(0, cells, false)).unwrap();
        let lines = i.rgba.chunks(4).filter(|p| *p == GRID_RGBA).count();
        let all = (i.width * i.height) as usize;
        assert!(lines > all / 50 && lines < all / 3, "{lines} of {all}");
        // A hex centre is clear.
        let c = hex::nearest_center(GridKind::HexRow, Point::new(1.5, 1.5));
        assert_ne!(px(&i, (c.x * 40.0) as u32, (c.y * 40.0) as u32), GRID_RGBA);
    }

    #[test]
    fn turned_parts_come_turned_clockwise() {
        let mut b = PrintBaker::new(&NoAssets, &NoImages, 10, false);
        b.add_level(0, scene(GridKind::Square));
        let cells = CellRect {
            x: 0.0,
            y: 0.0,
            w: 3.0,
            h: 2.0,
        };
        let i = b.image(&map(0, cells, true)).unwrap();
        assert_eq!((i.width, i.height), (20, 30));
        let src = DecodedImage {
            width: 2,
            height: 1,
            rgba: vec![1, 0, 0, 255, 2, 0, 0, 255],
        };
        let t = turned_clockwise(&src);
        assert_eq!((t.width, t.height), (1, 2));
        // The left pixel ends up on top.
        assert_eq!(t.rgba[0], 1);
        assert_eq!(t.rgba[4], 2);
    }

    #[test]
    fn parts_are_the_same_pixels_as_the_whole_level() {
        let s = scene(GridKind::Square);
        let mut b = PrintBaker::new(&NoAssets, &NoImages, 10, false);
        b.add_level(0, s.clone());
        let mut whole = bake_transparent(
            &s,
            &NoAssets,
            &NoImages,
            BakeOptions {
                pixels_per_cell: 10,
            },
        )
        .unwrap()
        .image;
        on_paper(&mut whole);
        let cells = CellRect {
            x: 1.5,
            y: 0.5,
            w: 2.0,
            h: 2.0,
        };
        let part = b.image(&map(0, cells, false)).unwrap();
        assert_eq!(part, crop(&whole, [1.5, 0.5, 2.0, 2.0], 10));
    }

    #[test]
    fn empty_map_prints_as_white_paper() {
        let mut b = PrintBaker::new(&NoAssets, &NoImages, 10, false);
        b.add_level(0, scene(GridKind::Square));
        let cells = CellRect {
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
        };
        let i = b.image(&map(0, cells, false)).unwrap();
        assert!(i.rgba.chunks(4).all(|p| p == [255, 255, 255, 255]));
    }

    #[test]
    fn an_unknown_level_fails() {
        let b = PrintBaker::new(&NoAssets, &NoImages, 10, false);
        let cells = CellRect {
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
        };
        assert_eq!(
            b.image(&map(9, cells, false)),
            Err(PartError::UnknownLevel(9))
        );
    }
}
