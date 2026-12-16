//! From print settings and levels to pages (ADR-0091).
//!
//! Marks (cut lines, glue hatching, seam numbers, labels) are placed only
//! where the paper is cut off (outside a cut line, [`CLEAR_CUT`] away from
//! it) or covered (a glue strip, [`CLEAR_COVER`] away from the edge lying
//! on it), so nothing but the map shows on the glued poster.

use super::arrange::{self, Arrangement, Item as ArrangeItem};
use super::model::{CellRect, Frame, Hatch, Item, Line, MapImage, Page, PageKind, PointMm, Text};
use super::overlay::{OverlayLevel, overlay_pages};
use super::paper::{MM_PER_CELL, Mm, Orientation, Paper, PaperSize, RectMm, cells_to_mm};
use super::sheets::{self, Edge, Sheet, SheetError, SheetGrid, SheetSettings, mirrored};

/// How far marks keep from a cut line, for a cut a little off.
pub const CLEAR_CUT: Mm = 1.5;
/// How far marks in a glue strip keep from the edge lying on it, for a
/// sheet glued a little off.
pub const CLEAR_COVER: Mm = 3.0;
/// The room below a level for its name.
pub const NAME_HEIGHT: Mm = 10.0;
/// The size of a level's name.
const NAME_SIZE: Mm = 6.0;
/// Cut lines.
const CUT_WIDTH: Mm = 0.25;
const CUT_DASH: Mm = 2.0;
/// The largest seam number.
const SEAM_SIZE: Mm = 6.0;
/// The duplex test's crosses: how far in from the page's corners, how large.
const TEST_INSET: Mm = 12.0;
const TEST_CROSS: Mm = 4.0;

/// A level to print.
#[derive(Debug, Clone, PartialEq)]
pub struct PrintLevel {
    /// The caller's key for it; images name it (`MapImage::level`).
    pub key: usize,
    /// Its name.
    pub name: String,
    /// Its size in cells.
    pub width: f64,
    /// See `width`.
    pub height: f64,
}

/// The size of the glued poster.
#[derive(Debug, Clone, PartialEq)]
pub enum ResultSize {
    /// The smallest size of the piece's family (A sizes for A pieces, US
    /// sizes for US ones) on which everything fits; beyond the largest, a
    /// custom size rounded up to whole centimetres. The default: a map
    /// that doesn't fill A0 isn't printed on A0.
    Suggested(Orientation),
    /// This paper, turned as given (auto: upright when it fits).
    Paper(PaperSize, Orientation),
    /// The smallest of these on which everything fits.
    Smallest(Vec<PaperSize>, Orientation),
}

impl Default for ResultSize {
    fn default() -> Self {
        ResultSize::Suggested(Orientation::Auto)
    }
}

/// The sizes a result is suggested from, for pieces of `piece`: A sizes
/// unless the piece is a US size.
pub fn suggested_sizes(piece: Paper) -> Vec<PaperSize> {
    let p = piece.portrait();
    let us = [PaperSize::Letter, PaperSize::Legal, PaperSize::Tabloid]
        .iter()
        .any(|s| {
            let q = s.paper();
            (q.width - p.width).abs() < 1.0 && (q.height - p.height).abs() < 1.0
        });
    if us {
        vec![
            PaperSize::Letter,
            PaperSize::Tabloid,
            PaperSize::AnsiC,
            PaperSize::AnsiD,
            PaperSize::AnsiE,
        ]
    } else {
        vec![
            PaperSize::A5,
            PaperSize::A4,
            PaperSize::A3,
            PaperSize::A2,
            PaperSize::A1,
            PaperSize::A0,
        ]
    }
}

/// The turns `orientation` allows.
fn turns(orientation: Orientation) -> Vec<Orientation> {
    match orientation {
        Orientation::Auto => vec![Orientation::Portrait, Orientation::Landscape],
        o => vec![o],
    }
}

type Chosen = (Paper, String, Arrangement, Arrangement);

/// The smallest of `sizes` (each turned as allowed) on which both sides fit.
fn smallest(
    front: &[ArrangeItem],
    back: &[ArrangeItem],
    sizes: &[PaperSize],
    orientation: Orientation,
) -> Option<Chosen> {
    let mut sorted = sizes.to_vec();
    sorted.sort_by(|a, b| a.paper().area().total_cmp(&b.paper().area()));
    sorted
        .iter()
        .find_map(|size| on_paper(front, back, size.paper(), &size.name(), orientation))
}

/// `paper` turned as allowed so both sides fit, preferring the way that
/// turns fewer levels (upright when equal).
fn on_paper(
    front: &[ArrangeItem],
    back: &[ArrangeItem],
    paper: Paper,
    name: &str,
    orientation: Orientation,
) -> Option<Chosen> {
    turns(orientation)
        .into_iter()
        .filter_map(|o| {
            let paper = paper.oriented(o);
            let f = arrange::arrange(front, paper);
            let b = arrange::arrange(back, paper);
            (f.fits(paper) && b.fits(paper)).then(|| (paper, name.to_string(), f, b))
        })
        .min_by_key(|(_, _, f, b)| f.turned() + b.turned())
}

/// The result size the settings ask for, with both sides arranged on it.
fn choose_result(
    front: &[ArrangeItem],
    back: &[ArrangeItem],
    s: &PrintSettings,
) -> Result<Chosen, PrintError> {
    match &s.result {
        ResultSize::Paper(size, orientation) => {
            if let Some(chosen) = on_paper(front, back, size.paper(), &size.name(), *orientation) {
                return Ok(chosen);
            }
            let mut first_failure = None;
            for o in turns(*orientation) {
                let paper = size.paper().oriented(o);
                let f = arrange::arrange(front, paper);
                let b = arrange::arrange(back, paper);
                if first_failure.is_none() {
                    let (is_back, a) = if f.fits(paper) {
                        (true, &b)
                    } else {
                        (false, &f)
                    };
                    first_failure = Some(PrintError::DoesNotFit {
                        back: is_back,
                        needed: Paper::new(a.width.max(paper.width), a.height.max(paper.height)),
                    });
                }
            }
            Err(first_failure.unwrap_or(PrintError::NoPaperFits))
        }
        ResultSize::Smallest(sizes, orientation) => {
            smallest(front, back, sizes, *orientation).ok_or(PrintError::NoPaperFits)
        }
        ResultSize::Suggested(orientation) => {
            let sizes = suggested_sizes(s.sheets.piece);
            if let Some(chosen) = smallest(front, back, &sizes, *orientation) {
                return Ok(chosen);
            }
            // Larger than every size: as large as needed, in whole cm, on
            // the largest size's width (turned as allowed), the smaller.
            let largest = sizes
                .iter()
                .map(|p| p.paper())
                .max_by(|a, b| a.area().total_cmp(&b.area()))
                .unwrap_or(PaperSize::A0.paper());
            let round = |v: Mm| (v / 10.0).ceil() * 10.0;
            let custom = turns(*orientation)
                .into_iter()
                .map(|o| {
                    let width = largest.oriented(o).width;
                    let f = arrange::arrange(front, Paper::new(width, Mm::INFINITY));
                    let b = arrange::arrange(back, Paper::new(width, Mm::INFINITY));
                    Paper::new(
                        round(f.width.max(b.width).max(1.0)),
                        round(f.height.max(b.height).max(1.0)),
                    )
                })
                .min_by(|a, b| a.area().total_cmp(&b.area()))
                .unwrap_or(largest);
            let f = arrange::arrange(front, custom);
            let b = arrange::arrange(back, custom);
            let name = PaperSize::Custom(custom).name();
            Ok((custom, name, f, b))
        }
    }
}

/// How the printer turns the paper for its back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Flip {
    /// Turned over its long edge (like a book, for upright pages).
    #[default]
    LongEdge,
    /// Turned over its short edge (like a calendar).
    ShortEdge,
}

/// Everything about a print.
#[derive(Debug, Clone, PartialEq)]
pub struct PrintSettings {
    /// The glued poster's size.
    pub result: ResultSize,
    /// The pieces.
    pub sheets: SheetSettings,
    /// How the printer turns the paper (double-sided).
    pub flip: Flip,
    /// Moves the back by this much (double-sided), as measured with the
    /// duplex test.
    pub back_offset: PointMm,
    /// Levels may be turned by 90° to fit.
    pub turn_levels: bool,
    /// Each level's name below it.
    pub names: bool,
}

impl Default for PrintSettings {
    fn default() -> Self {
        Self {
            result: ResultSize::default(),
            sheets: SheetSettings::default(),
            flip: Flip::default(),
            back_offset: PointMm::default(),
            turn_levels: true,
            names: true,
        }
    }
}

/// Why nothing can be printed.
#[derive(Debug, Clone, PartialEq)]
pub enum PrintError {
    /// No levels were chosen.
    NothingToPrint,
    /// A side's levels don't fit on the result size; `needed` is the
    /// size they'd take.
    DoesNotFit {
        /// The back side.
        back: bool,
        /// The size needed.
        needed: Paper,
    },
    /// None of the papers to pick from is large enough.
    NoPaperFits,
    /// The pieces can't hold anything.
    Sheets(SheetError),
}

impl std::fmt::Display for PrintError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PrintError::NothingToPrint => write!(f, "no levels to print"),
            PrintError::DoesNotFit { back, needed } => write!(
                f,
                "the {} needs {:.0} × {:.0} mm, larger than the result size",
                if *back { "back" } else { "front" },
                needed.width,
                needed.height
            ),
            PrintError::NoPaperFits => write!(f, "the levels don't fit on any of the paper sizes"),
            PrintError::Sheets(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for PrintError {}

/// A level placed on the result area.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// The level.
    pub level: PrintLevel,
    /// Where its map lies (front coordinates for the front, coordinates
    /// seen from behind for the back).
    pub map: RectMm,
    /// Turned by 90° clockwise.
    pub turned: bool,
    /// Where its name goes, if names are printed.
    pub name: Option<RectMm>,
}

/// A print laid out.
#[derive(Debug, Clone, PartialEq)]
pub struct PrintLayout {
    /// The glued poster's size, turned as used.
    pub result: Paper,
    /// Its name, e.g. `A2` (or its size, when custom).
    pub result_name: String,
    /// Which poster of how many, when printed as several.
    pub number: Option<(usize, usize)>,
    /// The levels on the front.
    pub front: Vec<Placed>,
    /// The levels on the back (seen from behind); empty single-sided.
    pub back: Vec<Placed>,
    /// The sheets.
    pub grid: SheetGrid,
    /// Every page, in printing order (front and back alternating when
    /// double-sided).
    pub pages: Vec<Page>,
}

impl PrintLayout {
    /// Whether it is printed on both sides.
    pub fn duplex(&self) -> bool {
        self.grid.cols.duplex
    }
}

fn items_for(levels: &[PrintLevel], s: &PrintSettings) -> Vec<ArrangeItem> {
    levels
        .iter()
        .map(|l| ArrangeItem {
            w: cells_to_mm(l.width),
            h: cells_to_mm(l.height) + if s.names { NAME_HEIGHT } else { 0.0 },
            turnable: s.turn_levels,
        })
        .collect()
}

/// How the chosen levels are spread over posters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Grouping {
    /// All on one poster (per side), arranged together.
    #[default]
    Together,
    /// One poster per level, each with its own size, sheets and cover;
    /// double-sided, the `n`th back level goes behind the `n`th front one.
    Separately,
}

/// What to print: the chosen levels for each side (only those are
/// printed), how they are grouped, and overlays.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PrintJob {
    /// Levels on the front.
    pub front: Vec<PrintLevel>,
    /// Levels on the back (double-sided when not empty).
    pub back: Vec<PrintLevel>,
    /// Together on one poster or one poster each.
    pub grouping: Grouping,
    /// Upper levels and roofs as lift-off pieces.
    pub overlays: Vec<OverlayLevel>,
}

/// Posters and overlays to print, one after another.
#[derive(Debug, Clone, PartialEq)]
pub struct PrintPlan {
    /// The posters.
    pub posters: Vec<PrintLayout>,
    /// The overlays' pages (covers and pieces), after the posters.
    pub overlays: Vec<Page>,
}

impl PrintPlan {
    /// Every page, in printing order.
    pub fn pages(&self) -> Vec<Page> {
        self.posters
            .iter()
            .flat_map(|p| p.pages.clone())
            .chain(self.overlays.iter().cloned())
            .collect()
    }

    /// How many sheets are printed, covers not counted.
    pub fn sheets(&self) -> usize {
        let overlay_sheets = self
            .overlays
            .iter()
            .filter(|p| matches!(p.kind, PageKind::Overlay(_)))
            .count();
        self.posters
            .iter()
            .map(|p| p.grid.sheets.len())
            .sum::<usize>()
            + overlay_sheets
    }
}

/// Lays out `job`: its levels on one poster or one per level, then its
/// overlays.
pub fn plan(job: &PrintJob, s: &PrintSettings) -> Result<PrintPlan, PrintError> {
    let (front, back) = (job.front.as_slice(), job.back.as_slice());
    let posters = if front.is_empty() && back.is_empty() {
        Vec::new()
    } else {
        match job.grouping {
            Grouping::Together => vec![layout(front, back, s)?],
            Grouping::Separately => {
                let count = front.len().max(back.len());
                (0..count)
                    .map(|i| {
                        let f: Vec<PrintLevel> = front.get(i).cloned().into_iter().collect();
                        let b: Vec<PrintLevel> = back.get(i).cloned().into_iter().collect();
                        let number = (count > 1).then_some((i + 1, count));
                        poster(&f, &b, s, number)
                    })
                    .collect::<Result<_, _>>()?
            }
        }
    };
    let overlays = overlay_pages(&job.overlays, s)?;
    if posters.is_empty() && overlays.is_empty() {
        return Err(PrintError::NothingToPrint);
    }
    Ok(PrintPlan { posters, overlays })
}

/// Lays out `front` and (double-sided, when not empty) `back` levels.
pub fn layout(
    front: &[PrintLevel],
    back: &[PrintLevel],
    s: &PrintSettings,
) -> Result<PrintLayout, PrintError> {
    poster(front, back, s, None)
}

/// One poster; `number` (n of m) prefixes its sheet labels (`2-C3`) and
/// names it on its cover.
fn poster(
    front: &[PrintLevel],
    back: &[PrintLevel],
    s: &PrintSettings,
    number: Option<(usize, usize)>,
) -> Result<PrintLayout, PrintError> {
    if front.is_empty() && back.is_empty() {
        return Err(PrintError::NothingToPrint);
    }
    let duplex = !back.is_empty();
    let front_items = items_for(front, s);
    let back_items = items_for(back, s);

    let (result, result_name, front_arr, back_arr) = choose_result(&front_items, &back_items, s)?;

    let front_placed = placed(front, &front_arr, s.names);
    let mut back_placed = placed(back, &back_arr, s.names);
    // Seen from behind, the back's arrangement starts at the right edge,
    // so it lies behind the front's (which starts at the left): the
    // fewest sheets carry both.
    let shift = result.width - back_arr.width;
    for p in &mut back_placed {
        p.map.x += shift;
        if let Some(name) = &mut p.name {
            name.x += shift;
        }
    }
    let occupied = |p: &[Placed]| -> Vec<RectMm> {
        p.iter()
            .flat_map(|p| std::iter::once(p.map).chain(p.name))
            .collect()
    };
    let back_in_front: Vec<RectMm> = occupied(&back_placed)
        .into_iter()
        .map(|r| mirrored(r, result.width))
        .collect();
    let sheet_settings = SheetSettings { duplex, ..s.sheets };
    let grid = sheets::sheet_grid(
        result,
        &occupied(&front_placed),
        &back_in_front,
        &sheet_settings,
    )
    .map_err(PrintError::Sheets)?;
    let mut grid = grid;
    if let Some((n, _)) = number {
        for sheet in &mut grid.sheets {
            sheet.label = format!("{n}-{}", sheet.label);
        }
    }

    let mut layout = PrintLayout {
        number,
        result,
        result_name,
        front: front_placed,
        back: back_placed,
        grid,
        pages: Vec::new(),
    };
    layout.pages = pages(&layout, s);
    Ok(layout)
}

fn placed(levels: &[PrintLevel], arr: &Arrangement, names: bool) -> Vec<Placed> {
    arr.placements
        .iter()
        .map(|p| {
            let l = &levels[p.item];
            let (w, h) = (cells_to_mm(l.width), cells_to_mm(l.height));
            let (mw, mh) = if p.turned { (h, w) } else { (w, h) };
            let map = RectMm::new(p.rect.x, p.rect.y, mw, mh);
            Placed {
                level: l.clone(),
                map,
                turned: p.turned,
                name: names.then(|| RectMm::new(map.x, map.bottom(), mw, NAME_HEIGHT)),
            }
        })
        .collect()
}

/// The overlap of two rectangles, if they share an area.
fn intersection(a: &RectMm, b: &RectMm) -> Option<RectMm> {
    let x0 = a.x.max(b.x);
    let y0 = a.y.max(b.y);
    let x1 = a.right().min(b.right());
    let y1 = a.bottom().min(b.bottom());
    (x1 > x0 && y1 > y0).then(|| RectMm::new(x0, y0, x1 - x0, y1 - y0))
}

/// The images and names of `placed` levels within `area` (same
/// coordinates as the placements).
fn content(placed: &[Placed], area: &RectMm) -> Vec<Item> {
    let mut items = Vec::new();
    for p in placed {
        if let Some(clip) = intersection(&p.map, area) {
            let (u0, v0) = (clip.x - p.map.x, clip.y - p.map.y);
            let (u1, v1) = (clip.right() - p.map.x, clip.bottom() - p.map.y);
            let cells = if p.turned {
                // Turned clockwise: level x runs down, level y runs left.
                let h = p.level.height;
                CellRect {
                    x: v0 / MM_PER_CELL,
                    y: h - u1 / MM_PER_CELL,
                    w: (v1 - v0) / MM_PER_CELL,
                    h: (u1 - u0) / MM_PER_CELL,
                }
            } else {
                CellRect {
                    x: u0 / MM_PER_CELL,
                    y: v0 / MM_PER_CELL,
                    w: (u1 - u0) / MM_PER_CELL,
                    h: (v1 - v0) / MM_PER_CELL,
                }
            };
            items.push(Item::Map(MapImage {
                level: p.level.key,
                cells,
                turned: p.turned,
                rect: clip,
                clip,
            }));
        }
        if let Some(name) = p.name
            && intersection(&name, area).is_some()
        {
            items.push(Item::Name(Text {
                center: PointMm::new(name.x + name.w / 2.0, name.y + name.h / 2.0),
                size: NAME_SIZE,
                text: p.level.name.clone(),
                gray: 0.0,
                bold: true,
                clip: Some(*area),
            }));
        }
    }
    items
}

/// Which side of a sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Face {
    /// The front.
    Front,
    /// The back.
    Back,
}

/// One of a sheet's sides: 0 left, 1 top, 2 right, 3 bottom.
fn side_edge(sheet: &Sheet, side: usize) -> Edge {
    sheet.edges.all()[side]
}

/// The part of a sheet that shows on the glued poster, grown by the
/// clearance marks keep at each side (front coordinates): marks must not
/// touch it.
pub fn forbidden(sheet: &Sheet, face: Face) -> RectMm {
    let vis = match face {
        Face::Front => sheet.visible_front,
        Face::Back => sheet.visible_back,
    };
    let grow = |side: usize| match (side_edge(sheet, side), face) {
        // Covered by the neighbour lying on this sheet.
        (Edge::Under { .. }, Face::Front) | (Edge::Over { .. }, Face::Back) => CLEAR_COVER,
        _ => CLEAR_CUT,
    };
    let (l, t, r, b) = (grow(0), grow(1), grow(2), grow(3));
    RectMm::new(vis.x - l, vis.y - t, vis.w + l + r, vis.h + t + b)
}

/// The strips of a sheet where marks may go on `face` (front
/// coordinates), with the side each lies at.
fn bands(sheet: &Sheet, overlap: Mm, face: Face) -> Vec<(usize, RectMm, bool)> {
    let p = sheet.printed;
    let vis = match face {
        Face::Front => sheet.visible_front,
        Face::Back => sheet.visible_back,
    };
    let mut out = Vec::new();
    for side in 0..4 {
        let edge = side_edge(sheet, side);
        // (from, to) across the side, and whether it is a hidden glue strip.
        let span: Option<(Mm, Mm, bool)> = match (edge, face) {
            (
                Edge::Under {
                    covered_from,
                    strip_end,
                    ..
                },
                Face::Front,
            ) => Some((covered_from + CLEAR_COVER, strip_end, true)),
            // Glued onto the neighbour's front strip.
            (Edge::Over { cut, .. }, Face::Back) => Some((cut, cut + overlap - CLEAR_COVER, true)),
            _ => edge.cut().map(|cut| {
                if side < 2 {
                    let start = if side == 0 { p.x } else { p.y };
                    (start, cut - CLEAR_CUT, false)
                } else {
                    let end = if side == 2 { p.right() } else { p.bottom() };
                    (cut + CLEAR_CUT, end, false)
                }
            }),
        };
        if let Some((a, b, glued)) = span {
            if b - a < 1.0 {
                continue;
            }
            let rect = if side % 2 == 0 {
                RectMm::new(a, vis.y, b - a, vis.h)
            } else {
                RectMm::new(vis.x, a, vis.w, b - a)
            };
            out.push((side, rect, glued));
        }
    }
    out
}

/// The size at which `text` fits across a band `across` wide (and at
/// most `cap`): texts are never turned, so in an upright band their width
/// counts, in a lying one their height.
fn fitting(text: &str, across: Mm, upright: bool, cap: Mm) -> Mm {
    let chars = text.chars().count().max(1) as f64;
    let by_width = if upright {
        across * 0.85 / (0.62 * chars)
    } else {
        Mm::INFINITY
    };
    cap.min(across * 0.7).min(by_width)
}

fn seam_text(seam: u32, band: &RectMm, side: usize, glued: bool) -> Item {
    let across = if side.is_multiple_of(2) {
        band.w
    } else {
        band.h
    };
    let cap = if glued { SEAM_SIZE } else { SEAM_SIZE / 2.0 };
    let size = fitting(&seam.to_string(), across, side.is_multiple_of(2), cap);
    Item::Text(Text {
        center: PointMm::new(band.x + band.w / 2.0, band.y + band.h / 2.0),
        size,
        text: seam.to_string(),
        gray: 0.1,
        bold: true,
        clip: None,
    })
}

/// The marks of a sheet of `grid` on `face`, in front coordinates.
pub fn sheet_marks(grid: &SheetGrid, sheet: &Sheet, face: Face) -> Vec<Item> {
    marks(grid, sheet, face, true)
}

/// [`sheet_marks`], with the cut lines of outer edges only if
/// `outer_cuts` (an overlay piece is cut along its outline instead).
pub(super) fn marks(grid: &SheetGrid, sheet: &Sheet, face: Face, outer_cuts: bool) -> Vec<Item> {
    let mut items = Vec::new();
    let p = sheet.printed;
    let bands = bands(sheet, grid.cols.overlap, face);
    if face == Face::Front {
        // Cut lines, just outside the cut, across the whole sheet.
        for side in 0..4 {
            let edge = side_edge(sheet, side);
            if !outer_cuts && matches!(edge, Edge::Outer { .. }) {
                continue;
            }
            if let Some(cut) = edge.cut() {
                let out = if side < 2 {
                    -CUT_WIDTH / 2.0
                } else {
                    CUT_WIDTH / 2.0
                };
                let at = cut + out;
                let (from, to) = if side % 2 == 0 {
                    (PointMm::new(at, p.y), PointMm::new(at, p.bottom()))
                } else {
                    (PointMm::new(p.x, at), PointMm::new(p.right(), at))
                };
                items.push(Item::Line(Line {
                    from,
                    to,
                    width: CUT_WIDTH,
                    dash: Some(CUT_DASH),
                    gray: 0.0,
                }));
            }
        }
    }
    for (side, band, glued) in &bands {
        if *glued {
            items.push(Item::Hatch(Hatch {
                rect: *band,
                spacing: 3.0,
                gray: 0.75,
            }));
        }
        if let Some(seam) = side_edge(sheet, *side).seam() {
            items.push(seam_text(seam, band, *side, *glued));
        }
    }
    // The sheet's name in the widest band, at its far end from the
    // seam number, which sits in the middle.
    if let Some((side, band, _)) = bands.iter().max_by(|a, b| {
        let w = |r: &RectMm, s: usize| if s.is_multiple_of(2) { r.w } else { r.h };
        w(&a.1, a.0).total_cmp(&w(&b.1, b.0))
    }) {
        let across = if side % 2 == 0 { band.w } else { band.h };
        let upright = side % 2 == 0;
        let long = format!("{} back", sheet.label);
        let label = match face {
            Face::Back if fitting(&long, across, upright, 4.0) >= 2.5 => long,
            _ => sheet.label.clone(),
        };
        let size = fitting(&label, across, upright, 4.0);
        let len = size * 0.62 * label.chars().count() as f64;
        let center = if side % 2 == 0 {
            PointMm::new(band.x + band.w / 2.0, band.y + size + 2.0)
        } else {
            PointMm::new(band.x + len / 2.0 + 2.0, band.y + band.h / 2.0)
        };
        items.push(Item::Text(Text {
            center,
            size,
            text: label,
            gray: 0.3,
            bold: false,
            clip: None,
        }));
    }
    items
}

fn pages(l: &PrintLayout, s: &PrintSettings) -> Vec<Page> {
    let margin = s.sheets.margin;
    let paper = l.grid.paper;
    let duplex = l.duplex();
    let upside_down = duplex
        && match s.flip {
            Flip::LongEdge => paper.is_landscape(),
            Flip::ShortEdge => !paper.is_landscape(),
        };
    let back_page = |kind, items| Page {
        paper,
        kind,
        upside_down,
        offset: s.back_offset,
        items,
    };
    let mut pages = vec![cover(l, s)];
    if duplex {
        pages.push(back_page(PageKind::DuplexTest, duplex_test(paper, false)));
    }
    for (i, sheet) in l.grid.sheets.iter().enumerate() {
        let p = sheet.printed;
        let mut items = content(&l.front, &p);
        items.extend(sheet_marks(&l.grid, sheet, Face::Front));
        let items = items
            .iter()
            .map(|it| it.moved(margin - p.x, margin - p.y))
            .collect();
        pages.push(Page {
            paper,
            kind: PageKind::Front(i),
            upside_down: false,
            offset: PointMm::default(),
            items,
        });
        if duplex {
            // Seen from behind: back coordinates are front ones mirrored.
            let w = l.result.width;
            let area = mirrored(p, w);
            let mut items = content(&l.back, &area);
            items.extend(
                sheet_marks(&l.grid, sheet, Face::Back)
                    .iter()
                    .map(|it| it.mirrored(w)),
            );
            let items = items
                .iter()
                .map(|it| it.moved(margin - area.x, margin - area.y))
                .collect();
            pages.push(back_page(PageKind::Back(i), items));
        }
    }
    pages
}

fn text(x: Mm, y: Mm, size: Mm, text: impl Into<String>, bold: bool) -> Item {
    Item::Text(Text {
        center: PointMm::new(x, y),
        size,
        text: text.into(),
        gray: 0.0,
        bold,
        clip: None,
    })
}

fn line(x0: Mm, y0: Mm, x1: Mm, y1: Mm, width: Mm) -> Item {
    Item::Line(Line {
        from: PointMm::new(x0, y0),
        to: PointMm::new(x1, y1),
        width,
        dash: None,
        gray: 0.0,
    })
}

fn frame(rect: RectMm, width: Mm, dash: Option<Mm>, gray: f32) -> Item {
    Item::Frame(Frame {
        rect,
        width,
        dash,
        gray,
    })
}

/// Where the duplex test's crosses are, from the page's top left corner.
fn test_crosses(paper: Paper) -> Vec<PointMm> {
    // In the corners, clear of the diagram; not symmetric, so a back
    // turned the wrong way shows.
    let (w, h) = (paper.width, paper.height);
    let i = TEST_INSET;
    vec![
        PointMm::new(i, i),
        PointMm::new(w - i, i),
        PointMm::new(i, h - i),
        PointMm::new(w - i, h - i),
        PointMm::new(w - 2.0 * i, h - i),
    ]
}

fn cross(c: PointMm, size: Mm) -> [Item; 2] {
    [
        line(c.x - size, c.y, c.x + size, c.y, 0.3),
        line(c.x, c.y - size, c.x, c.y + size, 0.3),
    ]
}

/// The duplex test: crosses that meet those on the cover's front when the
/// page is held against the light; `front` gives the cover's own ones.
fn duplex_test(paper: Paper, front: bool) -> Vec<Item> {
    let mut items = Vec::new();
    for c in test_crosses(paper) {
        // The back is seen from behind: mirrored.
        let c = if front {
            c
        } else {
            PointMm::new(paper.width - c.x, c.y)
        };
        items.extend(cross(c, TEST_CROSS));
    }
    if !front {
        let x = paper.width / 2.0;
        let y = paper.height * 0.3;
        items.push(text(x, y, 5.0, "Duplex test", true));
        items.push(text(
            x,
            y + 9.0,
            3.2,
            "Hold the page against the light: the crosses on both sides should meet.",
            false,
        ));
        items.push(text(
            x,
            y + 14.0,
            3.2,
            "If they don't, measure the shift and set it as the back offset.",
            false,
        ));
        items.push(text(
            x,
            y + 19.0,
            3.2,
            "If this text is upside down, switch the flip setting (long edge / short edge).",
            false,
        ));
    }
    items
}

/// The cover page: assembly diagram, settings, calibration.
fn cover(l: &PrintLayout, s: &PrintSettings) -> Page {
    let paper = l.grid.paper;
    let m = s.sheets.margin + 2.0 * TEST_INSET;
    let mut items = Vec::new();
    let cx = paper.width / 2.0;
    let mut y = m + 6.0;
    let title = match l.number {
        Some((n, of)) => format!("MapSloth poster {n} of {of}"),
        None => "MapSloth poster".to_string(),
    };
    items.push(text(cx, y, 7.0, title, true));
    y += 9.0;
    items.push(text(
        cx,
        y,
        3.2,
        format!(
            "Result {} ({:.0} × {:.0} mm) · 1 square = 25.4 mm",
            l.result_name, l.result.width, l.result.height,
        ),
        false,
    ));
    y += 5.0;
    items.push(text(
        cx,
        y,
        3.2,
        format!(
            "{} sheets of {:.0} × {:.0} mm{}",
            l.grid.sheets.len(),
            paper.width,
            paper.height,
            if l.duplex() {
                ", printed on both sides"
            } else {
                ""
            }
        ),
        false,
    ));
    y += 6.0;
    items.push(text(
        cx,
        y,
        3.0,
        "Print at 100 % (actual size), not \"fit to page\". Check the bar and the square below first.",
        true,
    ));
    if l.duplex() {
        y += 6.0;
        items.push(text(
            cx,
            y,
            3.2,
            "Use paper of 120–160 g/m², so the back doesn't show through.",
            false,
        ));
    }
    // Calibration: a 100 mm bar with centimetre ticks, and a 1-inch square.
    y += 10.0;
    let x0 = m;
    items.push(line(x0, y, x0 + 100.0, y, 0.4));
    for i in 0..=10 {
        let x = x0 + 10.0 * f64::from(i);
        let tick = if i % 5 == 0 { 4.0 } else { 2.0 };
        items.push(line(x, y - tick, x, y, 0.3));
    }
    items.push(text(x0 + 50.0, y + 4.5, 3.2, "100 mm", false));
    // Beside the bar, hanging down from it.
    let sq = RectMm::new(x0 + 115.0, y - 4.0, MM_PER_CELL, MM_PER_CELL);
    if sq.right() < paper.width - m {
        items.push(frame(sq, 0.4, None, 0.0));
        items.push(text(
            sq.x + sq.w / 2.0,
            sq.bottom() + 4.5,
            3.2,
            "1 inch",
            false,
        ));
    }
    y += MM_PER_CELL + 4.0;

    // Assembly diagram(s): the front, and the back seen from behind.
    let sides = if l.duplex() { 2 } else { 1 };
    let area_h = (paper.height - m - y) / sides as f64 - 8.0;
    let area_w = paper.width - 2.0 * m;
    let scale = (area_w / l.result.width).min(area_h / l.result.height);
    for side in 0..sides {
        let back = side == 1;
        let dw = l.result.width * scale;
        let dx = (paper.width - dw) / 2.0;
        let dy = y + 6.0;
        items.push(text(
            cx,
            y + 2.0,
            3.5,
            if back {
                "Back (seen from behind)"
            } else {
                "Front"
            },
            true,
        ));
        let to =
            |r: RectMm| RectMm::new(dx + r.x * scale, dy + r.y * scale, r.w * scale, r.h * scale);
        items.push(frame(
            to(RectMm::new(0.0, 0.0, l.result.width, l.result.height)),
            0.3,
            None,
            0.0,
        ));
        let placed = if back { &l.back } else { &l.front };
        for p in placed {
            let r = to(p.map);
            items.push(Item::Hatch(Hatch {
                rect: r,
                spacing: 2.0,
                gray: 0.85,
            }));
            items.push(frame(r, 0.2, None, 0.4));
            items.push(text(
                r.x + r.w / 2.0,
                r.y + r.h / 2.0,
                3.0,
                p.level.name.clone(),
                false,
            ));
        }
        for sheet in &l.grid.sheets {
            let vis = if back {
                mirrored(sheet.visible_back, l.result.width)
            } else {
                sheet.visible_front
            };
            let r = to(vis);
            items.push(frame(r, 0.2, Some(1.0), 0.2));
            items.push(text(r.x + 3.5, r.y + 2.5, 2.2, sheet.label.clone(), true));
            // Seam numbers where the seams are, on the front diagram.
            if !back {
                for (side, e) in [(2, sheet.edges.right), (3, sheet.edges.bottom)] {
                    if let Some(seam) = e.seam() {
                        let c = if side == 2 {
                            PointMm::new(r.right(), r.y + r.h / 2.0)
                        } else {
                            PointMm::new(r.x + r.w / 2.0, r.bottom())
                        };
                        items.push(text(c.x, c.y, 2.4, seam.to_string(), false));
                    }
                }
            }
        }
        y = dy + l.result.height * scale + 4.0;
    }
    if l.duplex() {
        items.extend(duplex_test(paper, true));
    }
    Page {
        paper,
        kind: PageKind::Cover,
        upside_down: false,
        offset: PointMm::default(),
        items,
    }
}

#[cfg(test)]
mod tests;
