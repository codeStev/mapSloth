//! Overlays (ADR-0091): an upper level, or a level's roof (its Overhead
//! layers), printed as lift-off pieces cut to what is drawn on it. Small
//! pieces of all overlays are packed together onto few sheets, turned by
//! 90° when that helps (ADR-0094); a piece larger than a sheet is split
//! into sheets like a poster, cut along its outline. One cover explains
//! them all.

use mapsloth_domain::{
    geometry::Point,
    id::LevelId,
    scene::{LayerKind, Scene},
};

use super::{
    bake::player_copy,
    layout::{PrintError, PrintSettings, marks},
    model::{CellRect, Frame, Item, MapImage, Outline, Page, PageKind, PointMm, Text},
    paper::{Mm, Orientation, Paper, RectMm, cells_to_mm},
    sheets::{SheetSettings, sheet_grid},
};
use crate::{
    bake::{BakeOptions, bake_transparent, drawn_shapes},
    paths,
    ports::{AssetImages, AssetLookup},
};

/// Holes smaller than this (cells²) are filled: too fiddly to cut out.
const SMALLEST_HOLE: f64 = 1.0;
/// How far a piece's outline may move when smoothed for scissors (cells).
const SMOOTHING: f64 = 0.03;
/// Paper around a piece: the image runs on into it (bleed), and its
/// label keeps clear of the cut.
const PAD: Mm = 3.0;
/// Room above a piece for its label (two lines).
const LABEL_BAND: Mm = 9.0;
const LABEL_SIZE: Mm = 2.8;
/// Space between packed pieces.
const SPACE: Mm = 4.0;
/// How finely drawn areas are traced (pixels per cell).
const TRACE_PPC: f64 = 8.0;
const TRACE_SIDE: f64 = 4096.0;

/// `scene`'s level `level` as players see its roof: only its Overhead
/// layers (ADR-0091).
pub fn roof_copy(scene: &Scene, level: LevelId) -> Option<Scene> {
    let mut roof = player_copy(scene, level)?;
    for layer in &mut roof.layers {
        if layer.kind != LayerKind::Overhead {
            layer.visible = false;
        }
    }
    roof.terrain = None;
    // Those on Overhead layers are the roof's.
    roof.paths.retain(|p| p.layer.is_some());
    roof.fluids.retain(|f| f.layer.is_some());
    roof.walls.clear();
    roof.doors.clear();
    roof.portals.clear();
    Some(roof)
}

/// `scene` without its roof (Overhead layers hidden): the level under a
/// roof overlay.
pub fn without_roof(mut scene: Scene) -> Scene {
    for layer in &mut scene.layers {
        if layer.kind == LayerKind::Overhead {
            layer.visible = false;
        }
    }
    scene
}

/// A piece of an overlay: one separate drawn area.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    /// Its outline, then its holes, in cells of the map.
    pub rings: Vec<Vec<Point>>,
    /// Its bounds, in cells.
    pub bounds: CellRect,
}

fn ring_area(ring: &[Point]) -> f64 {
    let n = ring.len();
    (0..n)
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            a.x * b.y - b.x * a.y
        })
        .sum::<f64>()
        .abs()
        / 2.0
}

/// The pieces of `scene` (an overlay's player or roof copy): its separate
/// drawn areas, outlines smoothed, small holes filled.
pub fn pieces(scene: &Scene, assets: &dyn AssetLookup, images: &dyn AssetImages) -> Vec<Piece> {
    let longest = scene.size.x.max(scene.size.y).max(1.0);
    let ppc = TRACE_PPC.min(TRACE_SIDE / longest).max(1.0) as u32;
    let Ok(baked) = bake_transparent(
        scene,
        assets,
        images,
        BakeOptions {
            pixels_per_cell: ppc,
        },
    ) else {
        return Vec::new();
    };
    drawn_shapes(&baked, scene.size)
        .into_iter()
        .map(|(outline, holes)| {
            let smooth = |ring: &[Point]| paths::simplify(ring, SMOOTHING);
            let mut rings = vec![smooth(&outline)];
            rings.extend(
                holes
                    .iter()
                    .filter(|h| ring_area(h) >= SMALLEST_HOLE)
                    .map(|h| smooth(h)),
            );
            let xs = || outline.iter().map(|p| p.x);
            let ys = || outline.iter().map(|p| p.y);
            let (x0, x1) = (
                xs().fold(f64::INFINITY, f64::min),
                xs().fold(f64::NEG_INFINITY, f64::max),
            );
            let (y0, y1) = (
                ys().fold(f64::INFINITY, f64::min),
                ys().fold(f64::NEG_INFINITY, f64::max),
            );
            Piece {
                rings,
                bounds: CellRect {
                    x: x0,
                    y: y0,
                    w: x1 - x0,
                    h: y1 - y0,
                },
            }
        })
        .collect()
}

/// An overlay to print.
#[derive(Debug, Clone, PartialEq)]
pub struct OverlayLevel {
    /// The caller's key of its level copy (`MapImage::level`).
    pub key: usize,
    /// Its name, e.g. `Upper floor` or `Tavern roof`.
    pub name: String,
    /// The name of the level it lies on.
    pub over: String,
    /// That level's key, if it is printed too.
    pub base: Option<usize>,
    /// How large one cell is printed (as on that level).
    pub cell: Mm,
    /// That level's size in cells.
    pub base_width: f64,
    /// See `base_width`.
    pub base_height: f64,
    /// Its pieces.
    pub pieces: Vec<Piece>,
}

/// Whether `p` lies inside `rings` (even-odd: holes are outside).
fn inside(rings: &[Vec<Point>], p: Point) -> bool {
    let mut odd = false;
    for ring in rings {
        let n = ring.len();
        for i in 0..n {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
                odd = !odd;
            }
        }
    }
    odd
}

/// A distance in cells as text: `14` or `14.5`.
fn cells_text(v: f64) -> String {
    let r = (v * 2.0).round() / 2.0;
    if r.fract() == 0.0 {
        format!("{r:.0}")
    } else {
        format!("{r:.1}")
    }
}

/// Where a piece goes, as text.
fn position(piece: &Piece) -> String {
    format!(
        "{} right, {} down",
        cells_text(piece.bounds.x),
        cells_text(piece.bounds.y)
    )
}

fn label_width(text: &str) -> Mm {
    LABEL_SIZE * 0.62 * text.chars().count() as f64
}

/// A small piece in its box: label band on top, the piece below.
#[derive(Debug, Clone)]
struct Boxed {
    oi: usize,
    pi: usize,
    turned: bool,
    w: Mm,
    h: Mm,
    title: String,
    place: String,
}

/// `overlay`'s piece `pi` boxed, turned or not.
fn boxed(overlay: &OverlayLevel, oi: usize, pi: usize, turned: bool) -> Boxed {
    let b = overlay.pieces[pi].bounds;
    let (pw, ph) = if turned { (b.h, b.w) } else { (b.w, b.h) };
    let title = format!("{} {}", overlay.name, pi + 1);
    let place = format!(
        "on {} at {}{}",
        overlay.over,
        position(&overlay.pieces[pi]),
        if turned { " (turned)" } else { "" }
    );
    Boxed {
        oi,
        pi,
        turned,
        w: (pw * overlay.cell + 2.0 * PAD)
            .max(label_width(&title))
            .max(label_width(&place)),
        h: ph * overlay.cell + 2.0 * PAD + LABEL_BAND,
        title,
        place,
    }
}

/// A row of boxes on a packed page.
struct Shelf {
    y: Mm,
    h: Mm,
    /// Where the next box goes.
    x: Mm,
}

/// A page being packed.
#[derive(Default)]
struct Packed {
    shelves: Vec<Shelf>,
    boxes: Vec<(Boxed, Mm, Mm)>,
}

/// `pieces` (each upright, then turned) packed into `area`: tallest
/// first, each into the first page and row it fits, upright if it can,
/// turned if only that fits there; a new row, then a new page, when none
/// holds it.
fn pack(pieces: Vec<[Boxed; 2]>, area: RectMm) -> Vec<Packed> {
    let fits = |b: &Boxed| b.w <= area.w + 1e-9 && b.h <= area.h + 1e-9;
    let mut pieces = pieces;
    pieces.sort_by(|a, b| {
        b[0].h
            .total_cmp(&a[0].h)
            .then((a[0].oi, a[0].pi).cmp(&(b[0].oi, b[0].pi)))
    });
    let mut pages: Vec<Packed> = Vec::new();
    for variants in pieces {
        let ways: Vec<&Boxed> = variants.iter().filter(|b| fits(b)).collect();
        let mut done = false;
        'pages: for page in &mut pages {
            // Into a row already there.
            for shelf in &mut page.shelves {
                for b in &ways {
                    if b.h <= shelf.h + 1e-9 && shelf.x + b.w <= area.right() + 1e-9 {
                        page.boxes.push(((*b).clone(), shelf.x, shelf.y));
                        shelf.x += b.w + SPACE;
                        done = true;
                        break 'pages;
                    }
                }
            }
            // Into a new row below the others.
            let y = page.shelves.last().map_or(area.y, |s| s.y + s.h + SPACE);
            for b in &ways {
                if y + b.h <= area.bottom() + 1e-9 {
                    page.shelves.push(Shelf {
                        y,
                        h: b.h,
                        x: area.x + b.w + SPACE,
                    });
                    page.boxes.push(((*b).clone(), area.x, y));
                    done = true;
                    break 'pages;
                }
            }
        }
        if !done && let Some(b) = ways.first() {
            pages.push(Packed {
                shelves: vec![Shelf {
                    y: area.y,
                    h: b.h,
                    x: area.x + b.w + SPACE,
                }],
                boxes: vec![((*b).clone(), area.x, area.y)],
            });
        }
    }
    pages
}

/// The pages of `overlays`: one cover for all of them, then their small
/// pieces packed together, then the sheets of large pieces split like a
/// poster. With [`Orientation::Auto`] the sheets are turned whichever way
/// needs fewer of them (upright when equal).
pub fn overlay_pages(
    overlays: &[OverlayLevel],
    s: &PrintSettings,
) -> Result<Vec<Page>, PrintError> {
    if overlays.is_empty() {
        return Ok(Vec::new());
    }
    let papers = match s.sheets.orientation {
        Orientation::Auto => vec![s.sheets.piece.portrait(), s.sheets.piece.landscape()],
        o => vec![s.sheets.piece.oriented(o)],
    };
    let mut best: Option<Vec<Page>> = None;
    for paper in papers {
        let pages = overlay_pages_on(overlays, s, paper)?;
        let sheets = |p: &[Page]| {
            p.iter()
                .filter(|p| matches!(p.kind, PageKind::Overlay(_)))
                .count()
        };
        if best.as_ref().is_none_or(|b| sheets(&pages) < sheets(b)) {
            best = Some(pages);
        }
    }
    Ok(best.unwrap_or_default())
}

/// [`overlay_pages`] with small pieces packed on `paper` (as turned).
fn overlay_pages_on(
    overlays: &[OverlayLevel],
    s: &PrintSettings,
    paper: Paper,
) -> Result<Vec<Page>, PrintError> {
    let m = s.sheets.margin;
    let area = RectMm::new(m, m, paper.width - 2.0 * m, paper.height - 2.0 * m);
    let fits = |b: &Boxed| b.w <= area.w + 1e-9 && b.h <= area.h + 1e-9;
    let mut small = Vec::new();
    let mut large = Vec::new();
    for (oi, overlay) in overlays.iter().enumerate() {
        for pi in 0..overlay.pieces.len() {
            let variants = [boxed(overlay, oi, pi, false), boxed(overlay, oi, pi, true)];
            if variants.iter().any(fits) {
                small.push(variants);
            } else {
                large.push((oi, pi));
            }
        }
    }
    let mut pages = covers(overlays, paper, m);
    let mut sheet_no = 0;
    for packed in pack(small, area) {
        let items = packed
            .boxes
            .iter()
            .flat_map(|(b, x, y)| piece_items(&overlays[b.oi], b, *x, *y))
            .collect();
        pages.push(Page {
            paper,
            kind: PageKind::Overlay(sheet_no),
            upside_down: false,
            offset: PointMm::default(),
            items,
        });
        sheet_no += 1;
    }
    for (oi, pi) in large {
        for page in split(&overlays[oi], oi, pi, s)? {
            pages.push(Page {
                kind: PageKind::Overlay(sheet_no),
                ..page
            });
            sheet_no += 1;
        }
    }
    Ok(pages)
}

/// A small piece in its box at `x`, `y`: label on top, image with
/// bleed (turned clockwise if the box is), cut line along the outline.
fn piece_items(overlay: &OverlayLevel, boxed: &Boxed, x: Mm, y: Mm) -> Vec<Item> {
    let (w, title, place) = (boxed.w, boxed.title.as_str(), boxed.place.as_str());
    let mm = |cells: f64| cells * overlay.cell;
    let piece = &overlay.pieces[boxed.pi];
    let b = piece.bounds;
    let pad = PAD / overlay.cell;
    let cells = CellRect {
        x: b.x - pad,
        y: b.y - pad,
        w: b.w + 2.0 * pad,
        h: b.h + 2.0 * pad,
    };
    let (pw, cw, ch) = if boxed.turned {
        (b.h, cells.h, cells.w)
    } else {
        (b.w, cells.w, cells.h)
    };
    // The piece's top left corner on the page (as turned).
    let ox = x + (w - mm(pw)) / 2.0;
    let oy = y + LABEL_BAND + PAD;
    let rect = RectMm::new(ox - PAD, oy - PAD, mm(cw), mm(ch));
    // Turned clockwise: the map's x runs down, its y runs left.
    let turned = boxed.turned;
    let to_page = |p: &Point| {
        if turned {
            PointMm::new(ox + mm(b.y + b.h - p.y), oy + mm(p.x - b.x))
        } else {
            PointMm::new(ox + mm(p.x - b.x), oy + mm(p.y - b.y))
        }
    };
    let label = |dy: Mm, text: &str, bold: bool| {
        Item::Text(Text {
            center: PointMm::new(x + w / 2.0, y + dy),
            size: LABEL_SIZE,
            text: text.to_string(),
            gray: 0.0,
            bold,
            clip: None,
        })
    };
    vec![
        Item::Map(MapImage {
            level: overlay.key,
            cells,
            turned,
            rect,
            clip: rect,
        }),
        Item::Outline(Outline {
            rings: piece
                .rings
                .iter()
                .map(|r| r.iter().map(to_page).collect())
                .collect(),
            width: 0.25,
            dash: Some(2.0),
            gray: 0.0,
        }),
        label(LABEL_SIZE / 2.0 + 0.5, title, true),
        label(LABEL_SIZE * 1.5 + 1.5, place, false),
    ]
}

/// A piece larger than a sheet, split into sheets like a poster and cut
/// along its outline.
fn split(
    overlay: &OverlayLevel,
    oi: usize,
    pi: usize,
    s: &PrintSettings,
) -> Result<Vec<Page>, PrintError> {
    let mm = |cells: f64| cells * overlay.cell;
    let piece = &overlay.pieces[pi];
    let b = piece.bounds;
    let pad = PAD / overlay.cell;
    // Piece-local millimetres, from its bounds' corner less the padding.
    let origin = Point::new(b.x - pad, b.y - pad);
    let result = Paper::new(mm(b.w + 2.0 * pad), mm(b.h + 2.0 * pad));
    // What it covers, in half cells, so sheets outside it are left out.
    let mut occupied = Vec::new();
    let step = 0.5;
    let mut cy = b.y;
    while cy < b.y + b.h {
        let mut cx = b.x;
        while cx < b.x + b.w {
            if inside(&piece.rings, Point::new(cx + step / 2.0, cy + step / 2.0)) {
                occupied.push(RectMm::new(
                    mm(cx - origin.x),
                    mm(cy - origin.y),
                    mm(step),
                    mm(step),
                ));
            }
            cx += step;
        }
        cy += step;
    }
    let sheets = SheetSettings {
        duplex: false,
        ..s.sheets
    };
    let mut grid = sheet_grid(result, &occupied, &[], &sheets).map_err(PrintError::Sheets)?;
    for sheet in &mut grid.sheets {
        sheet.label = format!("O{}.{}-{}", oi + 1, pi + 1, sheet.label);
    }
    let m = s.sheets.margin;
    let outline = Item::Outline(Outline {
        rings: piece
            .rings
            .iter()
            .map(|r| {
                r.iter()
                    .map(|p| PointMm::new(mm(p.x - origin.x), mm(p.y - origin.y)))
                    .collect()
            })
            .collect(),
        width: 0.25,
        dash: Some(2.0),
        gray: 0.0,
    });
    Ok(grid
        .sheets
        .iter()
        .map(|sheet| {
            let p = sheet.printed;
            let cells = CellRect {
                x: origin.x + p.x / overlay.cell,
                y: origin.y + p.y / overlay.cell,
                w: p.w / overlay.cell,
                h: p.h / overlay.cell,
            };
            let mut items = vec![
                Item::Map(MapImage {
                    level: overlay.key,
                    cells,
                    turned: false,
                    rect: p,
                    clip: p,
                }),
                outline.clone(),
            ];
            items.extend(marks(&grid, sheet, super::layout::Face::Front, false));
            Page {
                paper: grid.paper,
                kind: PageKind::Overlay(0),
                upside_down: false,
                offset: PointMm::default(),
                items: items.iter().map(|it| it.moved(m - p.x, m - p.y)).collect(),
            }
        })
        .collect())
}

/// The least size of a cover diagram's longer side, so its piece numbers
/// stay readable.
const DIAGRAM_MIN: Mm = 80.0;

/// The cover pages of `overlays`: how to use the pieces once, then each
/// overlay's diagram (its base level with every piece's outline and
/// number), as many to a page as stay [`DIAGRAM_MIN`] large.
fn covers(overlays: &[OverlayLevel], paper: Paper, margin: Mm) -> Vec<Page> {
    let m = margin + 8.0;
    let cx = paper.width / 2.0;
    let text = |y: Mm, size: Mm, t: &str, bold: bool| {
        Item::Text(Text {
            center: PointMm::new(cx, y),
            size,
            text: t.to_string(),
            gray: 0.0,
            bold,
            clip: None,
        })
    };
    let header = vec![
        text(m + 4.0, 6.0, "Overlays", true),
        text(
            m + 12.0,
            3.2,
            "Cut each piece along its dashed outline and lay it on its level; turn a turned piece back.",
            false,
        ),
        text(
            m + 17.0,
            3.2,
            "Positions count squares from the level's top left corner: right, then down.",
            false,
        ),
    ];
    let top = m + 26.0;
    let room = RectMm::new(m, top, paper.width - 2.0 * m, paper.height - top - m);
    // Diagrams per page, as columns × rows: the fewest pages whose
    // diagrams stay large, and of those the largest diagrams.
    let shapes = if paper.is_landscape() {
        [(1, 1), (2, 1), (2, 2)]
    } else {
        [(1, 1), (1, 2), (2, 2)]
    };
    let cell_of = |(c, r): (usize, usize)| (room.w / c as f64, room.h / r as f64);
    let diagram_size = |overlay: &OverlayLevel, (cw, ch): (Mm, Mm)| {
        let (bw, bh) = (
            cells_to_mm(overlay.base_width),
            cells_to_mm(overlay.base_height),
        );
        let scale = ((cw - 4.0) / bw).min((ch - 12.0) / bh);
        bw.max(bh) * scale
    };
    let pages = |(c, r): (usize, usize)| overlays.len().div_ceil(c * r);
    let (cols, rows) = shapes
        .into_iter()
        .filter(|&shape| {
            overlays
                .iter()
                .all(|o| diagram_size(o, cell_of(shape)) >= DIAGRAM_MIN)
        })
        // The first of equals wins: larger diagrams come first.
        .reduce(|best, shape| {
            if pages(shape) < pages(best) {
                shape
            } else {
                best
            }
        })
        .unwrap_or((1, 1));
    let per_page = cols * rows;
    let (cw, ch) = cell_of((cols, rows));
    overlays
        .chunks(per_page)
        .enumerate()
        .map(|(page_no, chunk)| {
            let mut items = header.clone();
            for (i, overlay) in chunk.iter().enumerate() {
                let oi = page_no * per_page + i;
                let cell = RectMm::new(
                    room.x + (i % cols) as f64 * cw,
                    room.y + (i / cols) as f64 * ch,
                    cw,
                    ch,
                );
                items.extend(diagram(overlay, oi, cell));
            }
            Page {
                paper,
                kind: PageKind::OverlayCover(page_no),
                upside_down: false,
                offset: PointMm::default(),
                items,
            }
        })
        .collect()
}

/// `overlay`'s diagram in `cell`: its title, then its base level with
/// every piece's outline and number.
fn diagram(overlay: &OverlayLevel, oi: usize, cell: RectMm) -> Vec<Item> {
    let mut items = vec![Item::Text(Text {
        center: PointMm::new(cell.x + cell.w / 2.0, cell.y + 4.0),
        size: 4.0,
        text: format!("Overlay {}: {} on {}", oi + 1, overlay.name, overlay.over),
        gray: 0.0,
        bold: true,
        clip: None,
    })];
    let top = cell.y + 10.0;
    let (aw, ah) = (cell.w - 4.0, cell.bottom() - top - 2.0);
    let (bw, bh) = (
        cells_to_mm(overlay.base_width),
        cells_to_mm(overlay.base_height),
    );
    let scale = (aw / bw).min(ah / bh);
    let dx = cell.x + (cell.w - bw * scale) / 2.0;
    let to = |p: &Point| {
        PointMm::new(
            dx + cells_to_mm(p.x) * scale,
            top + cells_to_mm(p.y) * scale,
        )
    };
    items.push(Item::Frame(Frame {
        rect: RectMm::new(dx, top, bw * scale, bh * scale),
        width: 0.3,
        dash: None,
        gray: 0.0,
    }));
    for (pi, piece) in overlay.pieces.iter().enumerate() {
        items.push(Item::Outline(Outline {
            rings: piece
                .rings
                .iter()
                .map(|r| r.iter().map(to).collect())
                .collect(),
            width: 0.3,
            dash: None,
            gray: 0.3,
        }));
        let c = to(&Point::new(
            piece.bounds.x + piece.bounds.w / 2.0,
            piece.bounds.y + piece.bounds.h / 2.0,
        ));
        items.push(Item::Text(Text {
            center: c,
            size: 3.5,
            text: (pi + 1).to_string(),
            gray: 0.0,
            bold: true,
            clip: None,
        }));
    }
    items
}

#[cfg(test)]
mod tests;
