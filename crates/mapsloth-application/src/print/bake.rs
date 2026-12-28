//! Baking the map parts of printed pages (ADR-0091): each part only its
//! area (`bake::bake_area`), from a clean player copy of its level, at the
//! print resolution (for the size a cell is printed), with
//! the grid drawn on, in the chosen colours (`tone`), walls as lines if
//! asked, and turned as placed. Print writers ask for one part at a time,
//! so memory stays at one part.

use std::{cell::RefCell, collections::HashMap};

use mapsloth_domain::{
    door::{DoorKind, DoorState},
    geometry::Point,
    id::LevelId,
    scene::{ContentHash, GridKind, LayerKind, Scene},
    wall::Block,
};

use super::{
    model::MapImage,
    paper::{MM_PER_INCH, Mm},
    tone::{ColourMode, Tone},
};
use crate::{
    bake::{BakeError, BakeOptions, bake_area_transparent, bake_transparent, level_view},
    doors, hex,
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

/// How printed map parts look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrintLook {
    /// Pixels per inch on paper.
    pub dpi: u32,
    /// The grid drawn on.
    pub grid: bool,
    /// Colour, greyscale or ink saving.
    pub colour: ColourMode,
    /// Walls drawn as black lines over their art.
    pub wall_lines: bool,
}

impl Default for PrintLook {
    fn default() -> Self {
        Self {
            dpi: 300,
            grid: true,
            colour: ColourMode::Colour,
            wall_lines: false,
        }
    }
}

/// Walls as lines on paper; doors and windows thinner, across their
/// opening; all with a white casing, so they show on dark tones too.
const WALL_MM: f64 = 0.8;
const DOOR_MM: f64 = 0.35;
const CASING_MM: f64 = 0.3;
const BLACK: [u8; 4] = [0, 0, 0, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];

/// How large the sample a level's tones are measured on may be.
const TONE_SAMPLE_SIDE: f64 = 1024.0;

/// Bakes map parts for printing.
pub struct PrintBaker<'a> {
    /// Each level, its tones when grey, and whether it is an overlay.
    levels: HashMap<usize, (Scene, Option<Tone>, bool)>,
    assets: &'a dyn AssetLookup,
    images: &'a dyn AssetImages,
    look: PrintLook,
    missing: RefCell<Vec<ContentHash>>,
}

impl<'a> PrintBaker<'a> {
    /// A baker of map parts that look as `look` says.
    pub fn new(assets: &'a dyn AssetLookup, images: &'a dyn AssetImages, look: PrintLook) -> Self {
        Self {
            levels: HashMap::new(),
            assets,
            images,
            look: PrintLook {
                dpi: look.dpi.max(1),
                ..look
            },
            missing: RefCell::new(Vec::new()),
        }
    }

    /// The level that map parts with `key` come from (see
    /// [`player_copy`]). Printed grey, its tones are measured here, once,
    /// from a small bake of the whole level.
    pub fn add_level(&mut self, key: usize, scene: Scene) {
        self.add(key, scene, false);
    }

    /// An overlay's level (see `overlay::roof_copy`): like
    /// [`add_level`](Self::add_level), but the grid only where it has art,
    /// so it doesn't run on across the paper around its pieces.
    pub fn add_overlay(&mut self, key: usize, scene: Scene) {
        self.add(key, scene, true);
    }

    fn add(&mut self, key: usize, scene: Scene, overlay: bool) {
        let tone = self.look.colour.is_grey().then(|| {
            let longest = scene.size.x.max(scene.size.y).max(1.0);
            let ppc = (TONE_SAMPLE_SIDE / longest).clamp(1.0, 8.0) as u32;
            let options = BakeOptions {
                pixels_per_cell: ppc,
            };
            match bake_transparent(&scene, self.assets, self.images, options) {
                Ok(b) => {
                    let mut sample = b.image;
                    on_paper(&mut sample);
                    Tone::of(&sample, self.look.colour)
                }
                Err(_) => Tone::of(
                    &DecodedImage {
                        width: 0,
                        height: 0,
                        rgba: Vec::new(),
                    },
                    self.look.colour,
                ),
            }
        });
        self.levels.insert(key, (scene, tone, overlay));
    }

    /// Assets that couldn't be decoded and were left out so far.
    pub fn missing(&self) -> Vec<ContentHash> {
        self.missing.borrow().clone()
    }
}

impl PageImages for PrintBaker<'_> {
    fn image(&self, map: &MapImage) -> Result<DecodedImage, PartError> {
        let (scene, tone, overlay) = self
            .levels
            .get(&map.level)
            .ok_or(PartError::UnknownLevel(map.level))?;
        let c = map.cells;
        let area = [c.x, c.y, c.w, c.h];
        let cell = map.cell();
        let ppc = (f64::from(self.look.dpi) * cell / MM_PER_INCH)
            .round()
            .max(1.0) as u32;
        let options = BakeOptions {
            pixels_per_cell: ppc,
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
        // Where something is drawn, before paper fills the rest.
        let drawn: Option<Vec<bool>> = overlay.then(|| {
            image
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| p[3] >= 128)
                .collect()
        });
        on_paper(&mut image);
        if let Some(tone) = tone {
            tone.apply(&mut image);
        }
        let origin = Point::new(c.x, c.y);
        if self.look.grid {
            draw_grid(
                &mut image,
                scene.grid.kind,
                origin,
                (ppc, cell),
                drawn.as_deref(),
            );
        }
        if self.look.wall_lines {
            draw_walls(&mut image, scene, origin, (ppc, cell));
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
    for px in image.rgba.as_chunks_mut::<4>().0 {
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
/// line width away lies in another cell. With `only` (per pixel), only
/// where it is true. `ppc` pixels and `cell` millimetres are one cell.
/// A line thinner than a pixel (the preview) is a pixel wide and as much
/// paler, so it looks as thin as on paper.
fn draw_grid(
    image: &mut DecodedImage,
    kind: GridKind,
    origin: Point,
    (ppc, cell): (u32, Mm),
    only: Option<&[bool]>,
) {
    if kind == GridKind::None {
        return;
    }
    let ppc = f64::from(ppc);
    let width = GRID_WIDTH_MM / cell;
    let half = (width / 2.0).max(0.51 / ppc);
    let strength = (width * ppc).min(1.0);
    for y in 0..image.height {
        for x in 0..image.width {
            if only.is_some_and(|o| !o[(y * image.width + x) as usize]) {
                continue;
            }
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
                for (c, line) in image.rgba[i..i + 4].iter_mut().zip(GRID_RGBA) {
                    let under = f64::from(*c);
                    *c = (under + (f64::from(line) - under) * strength).round() as u8;
                }
            }
        }
    }
}

/// Draws the level's walls (those that block movement) as black lines,
/// doors and windows as thin lines across their opening, secret doors as
/// wall, broken doors open.
fn draw_walls(image: &mut DecodedImage, scene: &Scene, origin: Point, scale: (u32, Mm)) {
    // The casing first, everywhere, then the lines, so no casing covers a
    // line where two walls meet.
    for casing in [true, false] {
        draw_wall_pass(image, scene, origin, scale, casing);
    }
}

fn draw_wall_pass(
    image: &mut DecodedImage,
    scene: &Scene,
    origin: Point,
    (ppc, cell): (u32, Mm),
    casing: bool,
) {
    let ppc = f64::from(ppc);
    let grow = if casing { 2.0 * CASING_MM } else { 0.0 };
    let colour = if casing { WHITE } else { BLACK };
    let mm = |v: f64| (v + grow) / cell;
    let stroke =
        |image: &mut DecodedImage, a, b, width| stroke(image, a, b, width, origin, ppc, colour);
    for wall in scene.level_walls() {
        if wall.blocks.movement == Block::None {
            continue;
        }
        for (i, pair) in wall.points.windows(2).enumerate() {
            let (a, b) = (pair[0], pair[1]);
            let at = |t: f64| Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
            let mut from = 0.0;
            for gap in doors::gaps(scene, wall, i) {
                let (g0, g1) = gap.span;
                let door = gap.door;
                stroke(image, at(from), at(g0.max(from)), mm(WALL_MM));
                match (door.kind, door.state) {
                    // Players mustn't find secret doors on paper.
                    (DoorKind::Secret, _) => stroke(image, at(g0), at(g1), mm(WALL_MM)),
                    (_, DoorState::Broken) => {}
                    _ => stroke(image, at(g0), at(g1), mm(DOOR_MM)),
                }
                from = from.max(g1);
            }
            stroke(image, at(from), b, mm(WALL_MM));
        }
    }
}

/// A line of `colour` from `a` to `b` (cells), `width` cells wide, on
/// `image` whose corner lies at `origin`.
fn stroke(
    image: &mut DecodedImage,
    a: Point,
    b: Point,
    width: f64,
    origin: Point,
    ppc: f64,
    colour: [u8; 4],
) {
    let half = (width / 2.0).max(0.51 / ppc);
    let px = |v: f64, o: f64| (v - o) * ppc;
    let (x0, x1) = (a.x.min(b.x) - half, a.x.max(b.x) + half);
    let (y0, y1) = (a.y.min(b.y) - half, a.y.max(b.y) + half);
    let clamp_x = |v: f64| v.clamp(0.0, f64::from(image.width)) as u32;
    let clamp_y = |v: f64| v.clamp(0.0, f64::from(image.height)) as u32;
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len2 = dx * dx + dy * dy;
    for y in clamp_y(px(y0, origin.y).floor())..clamp_y(px(y1, origin.y).ceil()) {
        for x in clamp_x(px(x0, origin.x).floor())..clamp_x(px(x1, origin.x).ceil()) {
            let p = Point::new(
                origin.x + (f64::from(x) + 0.5) / ppc,
                origin.y + (f64::from(y) + 0.5) / ppc,
            );
            let t = if len2 > 0.0 {
                (((p.x - a.x) * dx + (p.y - a.y) * dy) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let q = Point::new(a.x + dx * t, a.y + dy * t);
            if p.distance(q) <= half {
                let i = ((y * image.width + x) * 4) as usize;
                image.rgba[i..i + 4].copy_from_slice(&colour);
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

    fn look(dpi: u32, grid: bool) -> PrintLook {
        PrintLook {
            dpi,
            grid,
            ..PrintLook::default()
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
        let mut b = PrintBaker::new(&NoAssets, &NoImages, look(100, true));
        b.add_level(0, scene(GridKind::Square));
        let cells = CellRect {
            x: 1.0,
            y: 1.0,
            w: 2.0,
            h: 2.0,
        };
        let i = b.image(&map(0, cells, false)).unwrap();
        assert_eq!((i.width, i.height), (200, 200));
        // Borders at 0, 100 and 200 px; the middle of a cell stays clear.
        assert_eq!(px(&i, 0, 50), GRID_RGBA);
        assert_eq!(px(&i, 100, 50), GRID_RGBA);
        assert_eq!(px(&i, 50, 100), GRID_RGBA);
        assert_ne!(px(&i, 50, 50), GRID_RGBA);
        let mut plain = PrintBaker::new(&NoAssets, &NoImages, look(100, false));
        plain.add_level(0, scene(GridKind::Square));
        let i = plain.image(&map(0, cells, false)).unwrap();
        assert_ne!(px(&i, 100, 50), GRID_RGBA);
    }

    #[test]
    fn a_line_thinner_than_a_pixel_is_paler() {
        let mut b = PrintBaker::new(&NoAssets, &NoImages, look(20, true));
        b.add_level(0, scene(GridKind::Square));
        let cells = CellRect {
            x: 1.0,
            y: 1.0,
            w: 2.0,
            h: 2.0,
        };
        let i = b.image(&map(0, cells, false)).unwrap();
        let (line, paper) = (px(&i, 20, 10)[0], px(&i, 10, 10)[0]);
        // 0.3 mm at 20 dpi is about a quarter of a pixel.
        let full = f64::from(paper) - f64::from(GRID_RGBA[0]);
        let share = (f64::from(paper) - f64::from(line)) / full;
        assert!((0.2..0.28).contains(&share), "{share}");
    }

    #[test]
    fn hex_grids_draw_lines_too() {
        let mut b = PrintBaker::new(&NoAssets, &NoImages, look(100, true));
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
        assert!(lines > all / 100 && lines < all / 3, "{lines} of {all}");
        // A hex centre is clear.
        let c = hex::nearest_center(GridKind::HexRow, Point::new(1.5, 1.5));
        assert_ne!(
            px(&i, (c.x * 100.0) as u32, (c.y * 100.0) as u32),
            GRID_RGBA
        );
    }

    #[test]
    fn turned_parts_come_turned_clockwise() {
        let mut b = PrintBaker::new(&NoAssets, &NoImages, look(10, false));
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
        let mut b = PrintBaker::new(&NoAssets, &NoImages, look(10, false));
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
        let mut b = PrintBaker::new(&NoAssets, &NoImages, look(10, false));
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

    fn walled(kind: DoorKind, state: DoorState) -> Scene {
        use mapsloth_domain::{
            door::Door,
            id::{DoorId, WallId},
            opaque::Opaque,
            wall::{Blocking, Wall},
        };
        let mut s = scene(GridKind::Square);
        // A wall along y = 2 with a door in its middle (x 2.5 … 3.5).
        s.walls.push(Wall {
            id: WallId(1),
            points: vec![Point::new(0.0, 2.0), Point::new(6.0, 2.0)],
            blocks: Blocking::WALL,
            levels: Vec::new(),
            style: None,
            thickness: None,
            shadow: false,
            one_way: None,
            proximity: None,
            opaque: Opaque::default(),
        });
        s.doors.push(Door {
            id: DoorId(1),
            wall: WallId(1),
            segment: 0,
            span: (2.5 / 6.0, 3.5 / 6.0),
            kind,
            state,
            art: None,
            animation: Default::default(),
            sound: None,
            opaque: Opaque::default(),
        });
        s
    }

    /// How many black pixels the line at `x` (cells) has across y = 2.
    fn thickness(i: &DecodedImage, x: f64, ppc: f64) -> usize {
        let col = (x * ppc) as u32;
        (0..i.height)
            .filter(|&y| px(i, col, y) == [0, 0, 0, 255])
            .count()
    }

    #[test]
    fn walls_print_as_lines_and_secret_doors_stay_secret() {
        let lines = PrintLook {
            dpi: 100,
            grid: false,
            wall_lines: true,
            ..PrintLook::default()
        };
        let cells = CellRect {
            x: 0.0,
            y: 0.0,
            w: 6.0,
            h: 4.0,
        };
        let wall_px = (WALL_MM / 25.4 * 100.0).round() as usize;
        for (kind, state, door_line) in [
            (DoorKind::Door, DoorState::Closed, Some(false)),
            (DoorKind::Secret, DoorState::Closed, Some(true)),
            (DoorKind::Door, DoorState::Broken, None),
        ] {
            let mut b = PrintBaker::new(&NoAssets, &NoImages, lines);
            b.add_level(0, walled(kind, state));
            let i = b.image(&map(0, cells, false)).unwrap();
            assert!(thickness(&i, 1.0, 100.0).abs_diff(wall_px) <= 1, "the wall");
            let at_door = thickness(&i, 3.0, 100.0);
            match door_line {
                Some(true) => assert!(at_door.abs_diff(wall_px) <= 1, "{kind:?}: as wall"),
                Some(false) => assert!(at_door > 0 && at_door < wall_px, "{kind:?}: thin"),
                None => assert_eq!(at_door, 0, "{state:?}: open"),
            }
        }
        // Without the option, no lines.
        let mut b = PrintBaker::new(&NoAssets, &NoImages, look(100, false));
        b.add_level(0, walled(DoorKind::Door, DoorState::Closed));
        assert_eq!(
            thickness(&b.image(&map(0, cells, false)).unwrap(), 1.0, 100.0),
            0
        );
    }

    #[test]
    fn grey_parts_of_a_level_share_its_tones() {
        use mapsloth_domain::{color::Color, terrain::Terrain};
        let mut s = scene(GridKind::Square);
        let mut t = Terrain::with_slots(s.size, 2);
        t.colors[0] = Some(Color::rgb(200, 40, 40));
        t.colors[1] = Some(Color::rgb(40, 90, 40));
        for y in 0..t.height {
            for x in 0..t.width {
                let i = t.index(x, y);
                let w = if x < t.width / 2 { 0 } else { 255 };
                t.sample_mut(i).copy_from_slice(&[255 - w, w]);
            }
        }
        s.terrain = Some(t);
        let grey = PrintLook {
            dpi: 10,
            grid: false,
            colour: ColourMode::Greyscale,
            ..PrintLook::default()
        };
        let mut b = PrintBaker::new(&NoAssets, &NoImages, grey);
        b.add_level(0, s);
        // Two parts, each holding one colour only: still the level's tones.
        let left = b
            .image(&map(
                0,
                CellRect {
                    x: 0.0,
                    y: 0.0,
                    w: 2.0,
                    h: 4.0,
                },
                false,
            ))
            .unwrap();
        let right = b
            .image(&map(
                0,
                CellRect {
                    x: 4.0,
                    y: 0.0,
                    w: 2.0,
                    h: 4.0,
                },
                false,
            ))
            .unwrap();
        let whole = b
            .image(&map(
                0,
                CellRect {
                    x: 0.0,
                    y: 0.0,
                    w: 6.0,
                    h: 4.0,
                },
                false,
            ))
            .unwrap();
        assert!(super::super::tone::is_grey(&whole));
        assert_eq!(px(&left, 5, 5), px(&whole, 5, 5));
        assert_eq!(px(&right, 5, 5), px(&whole, 45, 5));
        // Red and green of equal brightness print differently.
        assert!(px(&left, 5, 5)[0].abs_diff(px(&right, 5, 5)[0]) > 40);
    }

    #[test]
    fn overlays_get_their_grid_only_where_they_have_art() {
        let mut b = PrintBaker::new(&NoAssets, &NoImages, look(50, true));
        b.add_overlay(0, scene(GridKind::Square));
        let cells = CellRect {
            x: 1.0,
            y: 1.0,
            w: 2.0,
            h: 2.0,
        };
        let i = b.image(&map(0, cells, false)).unwrap();
        // Nothing is drawn on this empty level: no grid, only paper.
        assert!(i.rgba.chunks(4).all(|p| p == [255, 255, 255, 255]));
    }

    #[test]
    fn an_unknown_level_fails() {
        let b = PrintBaker::new(&NoAssets, &NoImages, look(10, false));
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
