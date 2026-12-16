//! Overlays (ADR-0091): an upper level, or a level's roof (its Overhead
//! layers), printed as lift-off pieces cut to what is drawn on it. Small
//! pieces are packed onto few sheets; a piece larger than a sheet is split
//! into sheets like a poster, cut along its outline.

use mapsloth_domain::{
    geometry::Point,
    id::LevelId,
    scene::{LayerKind, Scene},
};

use super::{
    bake::player_copy,
    layout::{PrintError, PrintSettings, marks},
    model::{CellRect, Frame, Item, MapImage, Outline, Page, PageKind, PointMm, Text},
    paper::{MM_PER_CELL, Mm, Orientation, Paper, RectMm, cells_to_mm},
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
    roof.paths.clear();
    roof.fluids.clear();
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

/// The pages of `overlays`: per overlay a cover page, then its pieces;
/// page kinds count overlay sheets from `first_sheet`.
pub fn overlay_pages(
    overlays: &[OverlayLevel],
    s: &PrintSettings,
) -> Result<Vec<Page>, PrintError> {
    let paper = match s.sheets.orientation {
        Orientation::Auto => s.sheets.piece.portrait(),
        o => s.sheets.piece.oriented(o),
    };
    let m = s.sheets.margin;
    let area = RectMm::new(m, m, paper.width - 2.0 * m, paper.height - 2.0 * m);
    let mut pages = Vec::new();
    let mut sheet_no = 0;
    for (oi, overlay) in overlays.iter().enumerate() {
        pages.push(cover(overlay, oi, paper, m));
        // Small pieces packed, large ones split.
        let mut small = Vec::new();
        for (pi, piece) in overlay.pieces.iter().enumerate() {
            let title = format!("{} {}", overlay.name, pi + 1);
            let place = format!("on {} at {}", overlay.over, position(piece));
            let w = (cells_to_mm(piece.bounds.w) + 2.0 * PAD)
                .max(label_width(&title))
                .max(label_width(&place));
            let h = cells_to_mm(piece.bounds.h) + 2.0 * PAD + LABEL_BAND;
            if w <= area.w && h <= area.h {
                small.push((pi, w, h, title, place));
            } else {
                for page in split(overlay, oi, pi, s)? {
                    pages.push(Page {
                        kind: PageKind::Overlay(sheet_no),
                        ..page
                    });
                    sheet_no += 1;
                }
            }
        }
        small.sort_by(|a, b| b.2.total_cmp(&a.2).then(a.0.cmp(&b.0)));
        let mut page: Vec<Item> = Vec::new();
        let (mut x, mut y, mut row) = (area.x, area.y, 0.0_f64);
        let mut flush = |items: &mut Vec<Item>, pages: &mut Vec<Page>| {
            if !items.is_empty() {
                pages.push(Page {
                    paper,
                    kind: PageKind::Overlay(sheet_no),
                    upside_down: false,
                    offset: PointMm::default(),
                    items: std::mem::take(items),
                });
                sheet_no += 1;
            }
        };
        for (pi, w, h, title, place) in small {
            if x > area.x && x + w > area.right() + 1e-9 {
                x = area.x;
                y += row + SPACE;
                row = 0.0;
            }
            if y > area.y && y + h > area.bottom() + 1e-9 {
                flush(&mut page, &mut pages);
                x = area.x;
                y = area.y;
                row = 0.0;
            }
            page.extend(piece_items(overlay, pi, x, y, w, &title, &place));
            x += w + SPACE;
            row = row.max(h);
        }
        flush(&mut page, &mut pages);
    }
    Ok(pages)
}

/// A small piece in a box at `x`, `y` (`w` wide): label on top, image
/// with bleed, cut line along the outline.
fn piece_items(
    overlay: &OverlayLevel,
    pi: usize,
    x: Mm,
    y: Mm,
    w: Mm,
    title: &str,
    place: &str,
) -> Vec<Item> {
    let piece = &overlay.pieces[pi];
    let b = piece.bounds;
    // The piece's top left corner on the page.
    let ox = x + (w - cells_to_mm(b.w)) / 2.0;
    let oy = y + LABEL_BAND + PAD;
    let pad = PAD / MM_PER_CELL;
    let cells = CellRect {
        x: b.x - pad,
        y: b.y - pad,
        w: b.w + 2.0 * pad,
        h: b.h + 2.0 * pad,
    };
    let rect = RectMm::new(
        ox - PAD,
        oy - PAD,
        cells_to_mm(cells.w),
        cells_to_mm(cells.h),
    );
    let to_page =
        |p: &Point| PointMm::new(ox + cells_to_mm(p.x - b.x), oy + cells_to_mm(p.y - b.y));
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
            turned: false,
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
    let piece = &overlay.pieces[pi];
    let b = piece.bounds;
    let pad = PAD / MM_PER_CELL;
    // Piece-local millimetres, from its bounds' corner less the padding.
    let origin = Point::new(b.x - pad, b.y - pad);
    let result = Paper::new(cells_to_mm(b.w + 2.0 * pad), cells_to_mm(b.h + 2.0 * pad));
    // What it covers, in half cells, so sheets outside it are left out.
    let mut occupied = Vec::new();
    let step = 0.5;
    let mut cy = b.y;
    while cy < b.y + b.h {
        let mut cx = b.x;
        while cx < b.x + b.w {
            if inside(&piece.rings, Point::new(cx + step / 2.0, cy + step / 2.0)) {
                occupied.push(RectMm::new(
                    cells_to_mm(cx - origin.x),
                    cells_to_mm(cy - origin.y),
                    cells_to_mm(step),
                    cells_to_mm(step),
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
                    .map(|p| PointMm::new(cells_to_mm(p.x - origin.x), cells_to_mm(p.y - origin.y)))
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
                x: origin.x + p.x / MM_PER_CELL,
                y: origin.y + p.y / MM_PER_CELL,
                w: p.w / MM_PER_CELL,
                h: p.h / MM_PER_CELL,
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

/// An overlay's cover page: the base level with every piece's outline
/// and number.
fn cover(overlay: &OverlayLevel, oi: usize, paper: Paper, margin: Mm) -> Page {
    let m = margin + 8.0;
    let cx = paper.width / 2.0;
    let text = |y: Mm, size: Mm, t: String, bold: bool| {
        Item::Text(Text {
            center: PointMm::new(cx, y),
            size,
            text: t,
            gray: 0.0,
            bold,
            clip: None,
        })
    };
    let mut items = vec![
        text(
            m + 4.0,
            6.0,
            format!("Overlay {}: {} on {}", oi + 1, overlay.name, overlay.over),
            true,
        ),
        text(
            m + 12.0,
            3.2,
            "Cut each piece along its dashed outline and lay it on the printed level.".into(),
            false,
        ),
        text(
            m + 17.0,
            3.2,
            format!(
                "Positions count squares from {}'s top left corner: right, then down.",
                overlay.over
            ),
            false,
        ),
    ];
    let top = m + 26.0;
    let (aw, ah) = (paper.width - 2.0 * m, paper.height - top - m);
    let (bw, bh) = (
        cells_to_mm(overlay.base_width),
        cells_to_mm(overlay.base_height),
    );
    let scale = (aw / bw).min(ah / bh);
    let dx = (paper.width - bw * scale) / 2.0;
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
    Page {
        paper,
        kind: PageKind::OverlayCover(oi),
        upside_down: false,
        offset: PointMm::default(),
        items,
    }
}

#[cfg(test)]
mod tests;
