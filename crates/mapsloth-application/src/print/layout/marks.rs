//! A sheet's marks: cut lines, glue hatching, seam numbers, labels.
//!
//! They are placed only where the paper is cut off (outside a cut line,
//! [`CLEAR_CUT`] away from it) or covered (a glue strip, [`CLEAR_COVER`]
//! away from the edge lying on it), so nothing but the map shows on the
//! glued poster.

use super::super::{
    model::{Hatch, Item, Line, PointMm, Text},
    paper::{Mm, RectMm},
    sheets::{Edge, Sheet, SheetGrid},
};

/// How far marks keep from a cut line, for a cut a little off.
pub const CLEAR_CUT: Mm = 1.5;
/// How far marks in a glue strip keep from the edge lying on it, for a
/// sheet glued a little off.
pub const CLEAR_COVER: Mm = 3.0;
/// Cut lines.
const CUT_WIDTH: Mm = 0.25;
const CUT_DASH: Mm = 2.0;
/// The largest seam number.
const SEAM_SIZE: Mm = 6.0;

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
pub(in crate::print) fn marks(
    grid: &SheetGrid,
    sheet: &Sheet,
    face: Face,
    outer_cuts: bool,
) -> Vec<Item> {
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
