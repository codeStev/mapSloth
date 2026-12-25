//! From print settings and levels to pages (ADR-0091).
//!
//! Marks (cut lines, glue hatching, seam numbers, labels) are placed only
//! where the paper is cut off (outside a cut line, [`CLEAR_CUT`] away from
//! it) or covered (a glue strip, [`CLEAR_COVER`] away from the edge lying
//! on it), so nothing but the map shows on the glued poster.

use std::collections::HashMap;

use super::arrange::{self, Arrangement, Item as ArrangeItem};
use super::by_hand::ByHand;
use super::model::{CellRect, Frame, Hatch, Item, Line, MapImage, Page, PageKind, PointMm, Text};
use super::overlay::{OverlayLevel, overlay_pages};
use super::paper::{MM_PER_CELL, Mm, Orientation, Paper, PaperSize, RectMm};
use super::sheets::{self, Edge, Sheet, SheetError, SheetGrid, SheetSettings, mirrored};

/// How far marks keep from a cut line, for a cut a little off.
pub const CLEAR_CUT: Mm = 1.5;
/// How far marks in a glue strip keep from the edge lying on it, for a
/// sheet glued a little off.
pub const CLEAR_COVER: Mm = 3.0;
/// The room for a level's name, below or above it in the gap.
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
    /// How large one cell is printed. [`plan`] sets it as
    /// [`PrintSettings::scale`] asks.
    pub cell: Mm,
}

/// How large the maps are printed (ADR-0125).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Scale {
    /// One cell is this large; one inch for miniatures.
    Cell(Mm),
    /// As large as the result size holds ([`ResultSize::Suggested`]: one
    /// sheet), at most [`LARGEST_CELL`] a cell.
    Fit,
}

impl Default for Scale {
    fn default() -> Self {
        Scale::Cell(MM_PER_CELL)
    }
}

/// The least a cell is printed: below, nothing can be made out.
pub const SMALLEST_CELL: Mm = 1.0;
/// The most a cell is printed.
pub const LARGEST_CELL: Mm = 100.0;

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

/// What `arr`'s levels cover (in its own coordinates), each with a strip
/// `name_room` high below it for its name.
fn occupied(arr: &Arrangement, name_room: Mm) -> Vec<RectMm> {
    arr.placements
        .iter()
        .map(|p| RectMm::new(p.rect.x, p.rect.y, p.rect.w, p.rect.h + name_room))
        .collect()
}

/// `rects` of the back's arrangement (`back_width` wide) in front
/// coordinates: seen from behind, the back's arrangement starts at the
/// right edge of a result `width` wide, so it lies behind the front's
/// (which starts at the left) and the fewest sheets carry both.
fn back_in_front(rects: Vec<RectMm>, back_width: Mm, width: Mm) -> Vec<RectMm> {
    let shift = width - back_width;
    rects
        .into_iter()
        .map(|r| mirrored(RectMm::new(r.x + shift, r.y, r.w, r.h), width))
        .collect()
}

/// Both sides laid on a paper, and how many sheets that takes.
struct Candidate {
    chosen: Chosen,
    sheets: usize,
    /// Every name has room below its level on a printed sheet.
    names_kept: bool,
}

/// Both sides arranged on `paper` (as turned) with the fewest sheets
/// (then the fewest turns, then the lowest), if both fit, leaving
/// `name_room` below each level for its name. The front is chosen first,
/// then the back that adds the fewest sheets behind it.
fn best_on(
    front: &[ArrangeItem],
    back: &[ArrangeItem],
    paper: Paper,
    name: &str,
    sheets: &SheetSettings,
    name_room: Mm,
) -> Option<Candidate> {
    let area = Paper::new(paper.width, paper.height - name_room);
    if area.height <= 0.0 {
        return None;
    }
    let count = |f: &[RectMm], b: &[RectMm]| sheets::sheet_count(paper, f, b, sheets).ok();
    let pick = |items: &[ArrangeItem], cost: &dyn Fn(&Arrangement) -> Option<usize>| {
        arrange::candidates(items, area)
            .into_iter()
            .filter(|a| a.fits(area))
            .filter_map(|a| cost(&a).map(|n| (n, a)))
            .min_by(|(n, a), (m, b)| {
                n.cmp(m)
                    .then(a.turned().cmp(&b.turned()))
                    .then(a.height.total_cmp(&b.height))
            })
    };
    let (_, f) = pick(front, &|f| count(&occupied(f, name_room), &[]))?;
    let f_rects = occupied(&f, name_room);
    let (n, b) = pick(back, &|b| {
        count(
            &f_rects,
            &back_in_front(occupied(b, name_room), b.width, paper.width),
        )
    })?;
    Some(Candidate {
        chosen: (paper, name.to_string(), f, b),
        sheets: n,
        names_kept: name_room > 0.0,
    })
}

/// Of `sizes` (each turned as allowed), the one on which both sides need
/// the fewest sheets (ADR-0094); then the one that keeps every name below
/// its level, then fewer turns, then the smaller paper (upright when
/// equal). Names (when printed) get room below their levels unless
/// leaving it out saves sheets.
fn fewest_sheets(
    front: &[ArrangeItem],
    back: &[ArrangeItem],
    sizes: &[PaperSize],
    orientation: Orientation,
    s: &PrintSettings,
) -> Option<Chosen> {
    let mut sorted = sizes.to_vec();
    sorted.sort_by(|a, b| a.paper().area().total_cmp(&b.paper().area()));
    let rooms: &[Mm] = if s.names { &[NAME_HEIGHT, 0.0] } else { &[0.0] };
    let mut options = Vec::new();
    for size in &sorted {
        for o in turns(orientation) {
            for &room in rooms {
                options.extend(best_on(
                    front,
                    back,
                    size.paper().oriented(o),
                    &size.name(),
                    &s.sheets,
                    room,
                ));
            }
        }
    }
    let turned = |c: &Candidate| c.chosen.2.turned() + c.chosen.3.turned();
    // The first of equals wins: smaller papers and upright come first.
    options
        .into_iter()
        .reduce(|best, c| {
            let order = c
                .sheets
                .cmp(&best.sheets)
                .then(best.names_kept.cmp(&c.names_kept))
                .then(turned(&c).cmp(&turned(&best)))
                .then(c.chosen.0.area().total_cmp(&best.chosen.0.area()));
            if order.is_lt() { c } else { best }
        })
        .map(|c| c.chosen)
}

/// The result size the settings ask for, with both sides arranged on it.
fn choose_result(
    front: &[ArrangeItem],
    back: &[ArrangeItem],
    s: &PrintSettings,
) -> Result<Chosen, PrintError> {
    match &s.result {
        ResultSize::Paper(size, orientation) => {
            if let Some(chosen) = fewest_sheets(front, back, &[*size], *orientation, s) {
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
            fewest_sheets(front, back, sizes, *orientation, s).ok_or(PrintError::NoPaperFits)
        }
        ResultSize::Suggested(orientation) => {
            let sizes = suggested_sizes(s.sheets.piece);
            if let Some(chosen) = fewest_sheets(front, back, &sizes, *orientation, s) {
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
            let name_room = if s.names { NAME_HEIGHT } else { 0.0 };
            let custom = turns(*orientation)
                .into_iter()
                .map(|o| {
                    let width = largest.oriented(o).width;
                    let f = arrange::arrange(front, Paper::new(width, Mm::INFINITY));
                    let b = arrange::arrange(back, Paper::new(width, Mm::INFINITY));
                    Paper::new(
                        round(f.width.max(b.width).max(1.0)),
                        round(f.height.max(b.height).max(1.0) + name_room),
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
    /// How large the maps are printed on it.
    pub scale: Scale,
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
            scale: Scale::default(),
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
    /// Where its name goes: below the map, else above it, wherever a
    /// printed sheet shows it; none when names are off or it would only
    /// fit on a sheet that isn't printed (the cover still names it).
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
    /// How large one cell is printed.
    pub fn cell(&self) -> Mm {
        self.front
            .iter()
            .chain(&self.back)
            .map(|p| p.level.cell)
            .next()
            .unwrap_or(MM_PER_CELL)
    }

    /// Whether it is printed on both sides.
    pub fn duplex(&self) -> bool {
        self.grid.cols.duplex
    }
}

fn items_for(levels: &[PrintLevel], s: &PrintSettings) -> Vec<ArrangeItem> {
    levels
        .iter()
        .map(|l| ArrangeItem {
            w: l.width * l.cell,
            h: l.height * l.cell,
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
    /// The posters arranged by hand, in order; the others (and those whose
    /// levels changed since) are arranged automatically.
    pub by_hand: Vec<ByHand>,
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
    /// Whether any poster is printed on both sides.
    pub fn duplex(&self) -> bool {
        self.posters.iter().any(PrintLayout::duplex)
    }

    /// Every page, in printing order. In a double-sided print, one-sided
    /// pages (overlays, a poster without a back) get a blank back, so
    /// front and back alternate throughout.
    pub fn pages(&self) -> Vec<Page> {
        let backs = self.duplex();
        let one_sided = |page: &Page| {
            let blank = backs.then(|| Page {
                paper: page.paper,
                kind: PageKind::Blank,
                upside_down: false,
                offset: PointMm::default(),
                items: Vec::new(),
            });
            std::iter::once(page.clone()).chain(blank)
        };
        let mut pages = Vec::new();
        for poster in &self.posters {
            if poster.duplex() {
                pages.extend(poster.pages.iter().cloned());
            } else {
                pages.extend(poster.pages.iter().flat_map(one_sided));
            }
        }
        pages.extend(self.overlays.iter().flat_map(one_sided));
        pages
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

/// A cell's size as text: `25.4`, `20` or `7.35`.
pub fn cell_text(cell: Mm) -> String {
    let text = format!("{cell:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// `s` with its scale worked out for one poster: how large a cell is and
/// the result size to lay it out on.
fn scaled(
    front: &[PrintLevel],
    back: &[PrintLevel],
    s: &PrintSettings,
) -> Result<(Mm, PrintSettings), PrintError> {
    if let Scale::Cell(cell) = s.scale {
        return Ok((cell, s.clone()));
    }
    let result = match &s.result {
        // One sheet: what is left of it within its margins and cut lines.
        ResultSize::Suggested(o) => {
            let rim = 2.0 * (s.sheets.margin + s.sheets.bleed);
            let sheet = s.sheets.piece.portrait();
            let sheet = Paper::new((sheet.width - rim).max(0.0), (sheet.height - rim).max(0.0));
            ResultSize::Paper(PaperSize::Custom(sheet), *o)
        }
        other => other.clone(),
    };
    let (sizes, orientation) = match &result {
        ResultSize::Paper(size, o) => (vec![*size], *o),
        ResultSize::Smallest(sizes, o) => (sizes.clone(), *o),
        ResultSize::Suggested(o) => (Vec::new(), *o),
    };
    let room = if s.names { NAME_HEIGHT } else { 0.0 };
    let fits = |cell: Mm, paper: Paper| {
        let area = Paper::new(paper.width, (paper.height - room).max(0.0));
        [front, back].iter().all(|levels| {
            let items = items_for(&at_scale(levels, cell), s);
            arrange::arrange(&items, area).fits(area)
        })
    };
    let largest = |paper: Paper| {
        if !fits(SMALLEST_CELL, paper) {
            return None;
        }
        let (mut low, mut high) = (SMALLEST_CELL, LARGEST_CELL);
        if fits(high, paper) {
            return Some(high);
        }
        while high - low > 0.005 {
            let middle = (low + high) / 2.0;
            if fits(middle, paper) {
                low = middle;
            } else {
                high = middle;
            }
        }
        Some(low)
    };
    sizes
        .iter()
        .flat_map(|size| {
            turns(orientation)
                .into_iter()
                .map(|o| size.paper().oriented(o))
        })
        .filter_map(largest)
        .reduce(Mm::max)
        // Whole hundredths of a millimetre, as the cover says.
        .map(|cell| ((cell * 100.0).floor() / 100.0).max(SMALLEST_CELL))
        .map(|cell| {
            let settings = PrintSettings {
                result,
                ..s.clone()
            };
            (cell, settings)
        })
        .ok_or(PrintError::NoPaperFits)
}

/// `levels` printed with cells `cell` large.
fn at_scale(levels: &[PrintLevel], cell: Mm) -> Vec<PrintLevel> {
    levels
        .iter()
        .map(|l| PrintLevel { cell, ..l.clone() })
        .collect()
}

/// `overlays` as large as what they lie on is printed on `posters`; those
/// whose level isn't printed like the first poster, else as `s` says.
fn overlays_to_scale(
    overlays: &[OverlayLevel],
    posters: &[PrintLayout],
    s: &PrintSettings,
) -> Vec<OverlayLevel> {
    let fallback = match (posters.first(), s.scale) {
        (_, Scale::Cell(cell)) => cell,
        (Some(poster), Scale::Fit) => poster.cell(),
        (None, Scale::Fit) => MM_PER_CELL,
    };
    let mut cells: HashMap<usize, Mm> = posters
        .iter()
        .flat_map(|p| p.front.iter().chain(&p.back))
        .map(|p| (p.level.key, p.level.cell))
        .collect();
    // An overlay may lie on another one.
    for _ in overlays {
        for o in overlays {
            if let Some(cell) = o.base.and_then(|base| cells.get(&base).copied()) {
                cells.insert(o.key, cell);
            }
        }
    }
    overlays
        .iter()
        .map(|o| OverlayLevel {
            cell: cells.get(&o.key).copied().unwrap_or(fallback),
            ..o.clone()
        })
        .collect()
}

/// Lays out `job`: its levels on one poster or one per level, then its
/// overlays, all as large as the settings ask.
pub fn plan(job: &PrintJob, s: &PrintSettings) -> Result<PrintPlan, PrintError> {
    let (front, back) = (job.front.as_slice(), job.back.as_slice());
    let posters = if front.is_empty() && back.is_empty() {
        Vec::new()
    } else {
        match job.grouping {
            Grouping::Together => vec![poster(front, back, s, None, job.by_hand.first())?],
            Grouping::Separately => {
                let count = front.len().max(back.len());
                (0..count)
                    .map(|i| {
                        let f: Vec<PrintLevel> = front.get(i).cloned().into_iter().collect();
                        let b: Vec<PrintLevel> = back.get(i).cloned().into_iter().collect();
                        let number = (count > 1).then_some((i + 1, count));
                        poster(&f, &b, s, number, job.by_hand.get(i))
                    })
                    .collect::<Result<_, _>>()?
            }
        }
    };
    let overlays = overlay_pages(&overlays_to_scale(&job.overlays, &posters, s), s)?;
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
    poster(front, back, s, None, None)
}

/// A poster's size and where its levels lie on it.
struct Arranged {
    result: Paper,
    result_name: String,
    front: Vec<Placed>,
    back: Vec<Placed>,
}

/// Both sides arranged automatically, as `s` asks.
fn arranged(
    front: &[PrintLevel],
    back: &[PrintLevel],
    s: &PrintSettings,
) -> Result<Arranged, PrintError> {
    let (cell, s) = scaled(front, back, s)?;
    let (front, back) = (at_scale(front, cell), at_scale(back, cell));
    let (result, result_name, front_arr, back_arr) =
        choose_result(&items_for(&front, &s), &items_for(&back, &s), &s)?;
    let mut back_placed = placed(&back, &back_arr);
    let shift = result.width - back_arr.width;
    for p in &mut back_placed {
        p.map.x += shift;
    }
    Ok(Arranged {
        result,
        result_name,
        front: placed(&front, &front_arr),
        back: back_placed,
    })
}

/// One poster; `number` (n of m) prefixes its sheet labels (`2-C3`) and
/// names it on its cover. `by_hand` says where its levels lie, if it
/// still holds them all.
fn poster(
    front: &[PrintLevel],
    back: &[PrintLevel],
    s: &PrintSettings,
    number: Option<(usize, usize)>,
    by_hand: Option<&ByHand>,
) -> Result<PrintLayout, PrintError> {
    if front.is_empty() && back.is_empty() {
        return Err(PrintError::NothingToPrint);
    }
    let put = by_hand.and_then(|h| {
        Some(Arranged {
            result: h.result,
            result_name: h.result_name.clone(),
            front: h.placed(front, false)?,
            back: h.placed(back, true)?,
        })
    });
    let Arranged {
        result,
        result_name,
        front: mut front_placed,
        back: mut back_placed,
    } = match put {
        Some(put) => put,
        None => arranged(front, back, s)?,
    };
    let sheet_settings = SheetSettings {
        duplex: !back.is_empty(),
        ..s.sheets
    };
    let grid = sheets::sheet_grid(
        result,
        &ByHand::covers(&front_placed, false, result.width),
        &ByHand::covers(&back_placed, true, result.width),
        &sheet_settings,
    )
    .map_err(PrintError::Sheets)?;
    if s.names {
        place_names(&mut front_placed, |r| shown(&grid, r, Face::Front));
        place_names(&mut back_placed, |r| {
            shown(&grid, mirrored(r, result.width), Face::Back)
        });
    }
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

fn placed(levels: &[PrintLevel], arr: &Arrangement) -> Vec<Placed> {
    arr.placements
        .iter()
        .map(|p| {
            let l = &levels[p.item];
            let (w, h) = (l.width * l.cell, l.height * l.cell);
            let (mw, mh) = if p.turned { (h, w) } else { (w, h) };
            Placed {
                level: l.clone(),
                map: RectMm::new(p.rect.x, p.rect.y, mw, mh),
                turned: p.turned,
                name: None,
            }
        })
        .collect()
}

/// Each level's name below its map, else above it (in the gap to the
/// row above; never above the first row), where `shows` it.
fn place_names(placed: &mut [Placed], shows: impl Fn(RectMm) -> bool) {
    for p in placed {
        let m = p.map;
        let below = RectMm::new(m.x, m.bottom(), m.w, NAME_HEIGHT);
        let above =
            (m.y >= NAME_HEIGHT).then(|| RectMm::new(m.x, m.y - NAME_HEIGHT, m.w, NAME_HEIGHT));
        p.name = std::iter::once(below).chain(above).find(|r| shows(*r));
    }
}

/// Whether all of `r` (front coordinates) lies on the result and shows
/// on printed sheets' `face`.
fn shown(grid: &SheetGrid, r: RectMm, face: Face) -> bool {
    const EPS: Mm = 1e-6;
    let (cols, rows) = (&grid.cols, &grid.rows);
    if r.x < -EPS || r.y < -EPS || r.right() > cols.extent + EPS || r.bottom() > rows.extent + EPS {
        return false;
    }
    let visible = |axis: &sheets::Axis, i: usize| match face {
        Face::Front => axis.visible_front(i),
        Face::Back => axis.visible_back(i),
    };
    (0..rows.count).all(|row| {
        (0..cols.count).all(|col| {
            let (x0, x1) = visible(cols, col);
            let (y0, y1) = visible(rows, row);
            !RectMm::new(x0, y0, x1 - x0, y1 - y0).overlaps(&r) || grid.sheet(col, row).is_some()
        })
    })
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
                    x: v0 / p.level.cell,
                    y: h - u1 / p.level.cell,
                    w: (v1 - v0) / p.level.cell,
                    h: (u1 - u0) / p.level.cell,
                }
            } else {
                CellRect {
                    x: u0 / p.level.cell,
                    y: v0 / p.level.cell,
                    w: (u1 - u0) / p.level.cell,
                    h: (v1 - v0) / p.level.cell,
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
            "Result {} ({:.0} × {:.0} mm) · 1 square = {} mm",
            l.result_name,
            l.result.width,
            l.result.height,
            cell_text(l.cell()),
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
