//! Splitting the result area into sheets (ADR-0091).
//!
//! Along each axis sheet `i` is cut at `i × step` (its left or top edge;
//! the first at 0) and lies on top of sheet `i − 1`'s **glue strip**,
//! `overlap` wide. Single-sided, the strip's own edge is never seen;
//! double-sided, the other sheet lies on top from behind, so that edge is
//! cut too. The image runs `bleed` past every cut line, so a cut a little
//! off (or a back printed a little shifted) leaves no white edge.
//!
//! All positions are millimetres on the front of the result area, from its
//! top left corner.

use super::paper::{Mm, Orientation, Paper, RectMm};

/// How the result is split into pieces.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SheetSettings {
    /// The paper the printer prints on (either way round).
    pub piece: Paper,
    /// How the pieces are turned.
    pub orientation: Orientation,
    /// The border the printer can't print on, at every side.
    pub margin: Mm,
    /// How far neighbouring sheets overlap: the glue strip.
    pub overlap: Mm,
    /// How far the image runs past a cut line; the marks of a cut side
    /// (seam number, label) are printed there and cut off.
    pub bleed: Mm,
    /// Printed on both sides.
    pub duplex: bool,
}

impl Default for SheetSettings {
    fn default() -> Self {
        Self {
            piece: super::paper::PaperSize::A4.paper(),
            orientation: Orientation::Auto,
            margin: 5.0,
            overlap: 10.0,
            bleed: 6.0,
            duplex: false,
        }
    }
}

/// Why no sheets can be laid out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SheetError {
    /// Margins, overlap and bleed leave too little of the piece: each
    /// further sheet would add only this much (or nothing).
    PieceTooSmall {
        /// What each further sheet would add.
        step: Mm,
    },
}

impl std::fmt::Display for SheetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SheetError::PieceTooSmall { step } => write!(
                f,
                "margin, overlap and bleed leave only {step:.0} mm of each piece; use a larger piece or smaller margins"
            ),
        }
    }
}

impl std::error::Error for SheetError {}

/// The least a further sheet must add, so posters don't become hundreds
/// of slivers.
pub const MIN_STEP: Mm = 20.0;

/// The sheets along one axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Axis {
    /// How many sheets.
    pub count: usize,
    /// How far each further sheet's cut line moves on.
    pub step: Mm,
    /// What the printer prints of a piece along this axis.
    pub printable: Mm,
    /// See [`SheetSettings::overlap`].
    pub overlap: Mm,
    /// See [`SheetSettings::bleed`].
    pub bleed: Mm,
    /// The result's length along this axis.
    pub extent: Mm,
    /// See [`SheetSettings::duplex`].
    pub duplex: bool,
}

impl Axis {
    /// The sheets covering `extent` with pieces `paper_len` long.
    pub fn new(extent: Mm, paper_len: Mm, s: &SheetSettings) -> Result<Self, SheetError> {
        let printable = paper_len - 2.0 * s.margin;
        let bleeds = if s.duplex { 2.0 } else { 1.0 };
        let step = printable - s.overlap - bleeds * s.bleed;
        if step < MIN_STEP {
            return Err(SheetError::PieceTooSmall {
                step: step.max(0.0),
            });
        }
        // The last sheet must reach the far edge plus its bleed.
        let need = extent + 2.0 * s.bleed - printable;
        let count = if need <= 1e-9 {
            1
        } else {
            (need / step - 1e-9).ceil() as usize + 1
        };
        Ok(Self {
            count,
            step,
            printable,
            overlap: s.overlap,
            bleed: s.bleed,
            extent,
            duplex: s.duplex,
        })
    }

    /// Where sheet `i` is cut on its near side.
    pub fn cut(&self, i: usize) -> Mm {
        i as f64 * self.step
    }

    /// What sheet `i` prints: from `bleed` before its near cut, `printable` long.
    pub fn printed(&self, i: usize) -> (Mm, Mm) {
        let start = self.cut(i) - self.bleed;
        (start, start + self.printable)
    }

    /// What of sheet `i`'s front shows on the glued result.
    pub fn visible_front(&self, i: usize) -> (Mm, Mm) {
        let end = if i + 1 == self.count {
            self.extent
        } else {
            self.cut(i + 1)
        };
        (self.cut(i), end)
    }

    /// What of sheet `i`'s back shows on the glued result (in front
    /// coordinates): from behind, each sheet lies on top of its far
    /// neighbour's strip.
    pub fn visible_back(&self, i: usize) -> (Mm, Mm) {
        let start = if i == 0 {
            0.0
        } else {
            self.cut(i) + self.overlap
        };
        let end = if i + 1 == self.count {
            self.extent
        } else {
            self.cut(i + 1) + self.overlap
        };
        (start, end)
    }
}

/// One side of a sheet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Edge {
    /// No neighbour here: cut at `cut`.
    Outer {
        /// Where the cut line runs.
        cut: Mm,
    },
    /// This sheet is cut at `cut` and lies on top of the neighbour's glue
    /// strip (seen from the front).
    Over {
        /// The seam's number, the same on both sheets.
        seam: u32,
        /// Where the cut line runs.
        cut: Mm,
    },
    /// This sheet's glue strip runs from `covered_from` (where the
    /// neighbour's cut lands) to `strip_end`, under the neighbour (seen
    /// from the front). Double-sided, the strip's end is cut too.
    Under {
        /// The seam's number, the same on both sheets.
        seam: u32,
        /// Where the neighbour's edge lies on this sheet.
        covered_from: Mm,
        /// The far end of the strip.
        strip_end: Mm,
        /// Double-sided: the cut line at `strip_end`.
        cut: Option<Mm>,
    },
}

impl Edge {
    /// The seam's number, if this side is glued to a neighbour.
    pub fn seam(&self) -> Option<u32> {
        match self {
            Edge::Outer { .. } => None,
            Edge::Over { seam, .. } | Edge::Under { seam, .. } => Some(*seam),
        }
    }

    /// Where this side is cut, if it is.
    pub fn cut(&self) -> Option<Mm> {
        match self {
            Edge::Outer { cut } | Edge::Over { cut, .. } => Some(*cut),
            Edge::Under { cut, .. } => *cut,
        }
    }
}

/// The four sides of a sheet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Edges {
    /// The left side.
    pub left: Edge,
    /// The top side.
    pub top: Edge,
    /// The right side.
    pub right: Edge,
    /// The bottom side.
    pub bottom: Edge,
}

impl Edges {
    /// All four, left, top, right, bottom.
    pub fn all(&self) -> [Edge; 4] {
        [self.left, self.top, self.right, self.bottom]
    }
}

/// One printed sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    /// Its column, from 0.
    pub col: usize,
    /// Its row, from 0.
    pub row: usize,
    /// Its name: column letter and row number, e.g. `C2`.
    pub label: String,
    /// What it prints, on the front of the result area.
    pub printed: RectMm,
    /// What of its front shows on the glued result.
    pub visible_front: RectMm,
    /// What of its back shows on the glued result (front coordinates).
    pub visible_back: RectMm,
    /// How each side is cut or glued.
    pub edges: Edges,
}

/// The result area split into sheets.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetGrid {
    /// The piece, turned as used.
    pub paper: Paper,
    /// The sheets across.
    pub cols: Axis,
    /// The sheets down.
    pub rows: Axis,
    /// The sheets that print something, row by row.
    pub sheets: Vec<Sheet>,
    /// How many seams are numbered (1 to `seams`).
    pub seams: u32,
}

impl SheetGrid {
    /// The sheet at `col`, `row`, if it is printed.
    pub fn sheet(&self, col: usize, row: usize) -> Option<&Sheet> {
        self.sheets.iter().find(|s| s.col == col && s.row == row)
    }
}

/// The name of column `i`: A … Z, AA, AB, ….
pub fn column_name(i: usize) -> String {
    let mut n = i + 1;
    let mut out = Vec::new();
    while n > 0 {
        let d = (n - 1) % 26;
        out.push(b'A' + d as u8);
        n = (n - 1) / 26;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// The result area (`result`, as turned) split into sheets. A sheet is
/// printed only if something of `front` (or, double-sided, of `back`,
/// given in front coordinates) shows on it. With
/// [`Orientation::Auto`] the pieces are turned whichever way needs fewer
/// sheets (upright when equal).
pub fn sheet_grid(
    result: Paper,
    front: &[RectMm],
    back: &[RectMm],
    s: &SheetSettings,
) -> Result<SheetGrid, SheetError> {
    match s.orientation {
        Orientation::Auto => {
            let upright = grid(result, s.piece.portrait(), front, back, s);
            let lying = grid(result, s.piece.landscape(), front, back, s);
            match (upright, lying) {
                (Ok(u), Ok(l)) => Ok(if l.sheets.len() < u.sheets.len() {
                    l
                } else {
                    u
                }),
                (Ok(u), Err(_)) => Ok(u),
                (Err(_), Ok(l)) => Ok(l),
                (Err(e), Err(_)) => Err(e),
            }
        }
        o => grid(result, s.piece.oriented(o), front, back, s),
    }
}

/// Which sheets print something, row by row: those where something of
/// `front` shows (or, `duplex`, of `back`, in front coordinates).
fn printed(
    cols: &Axis,
    rows: &Axis,
    front: &[RectMm],
    back: &[RectMm],
    duplex: bool,
) -> Vec<Vec<bool>> {
    let rect = |(x0, x1): (Mm, Mm), (y0, y1): (Mm, Mm)| RectMm::new(x0, y0, x1 - x0, y1 - y0);
    let shows = |r: &RectMm, on: &[RectMm]| on.iter().any(|o| o.overlaps(r));
    (0..rows.count)
        .map(|row| {
            (0..cols.count)
                .map(|col| {
                    shows(
                        &rect(cols.visible_front(col), rows.visible_front(row)),
                        front,
                    ) || (duplex
                        && shows(&rect(cols.visible_back(col), rows.visible_back(row)), back))
                })
                .collect()
        })
        .collect()
}

/// How many sheets [`sheet_grid`] prints for the same arguments, without
/// laying them out: cheap enough to compare many arrangements.
pub fn sheet_count(
    result: Paper,
    front: &[RectMm],
    back: &[RectMm],
    s: &SheetSettings,
) -> Result<usize, SheetError> {
    let count = |paper: Paper| -> Result<usize, SheetError> {
        let cols = Axis::new(result.width, paper.width, s)?;
        let rows = Axis::new(result.height, paper.height, s)?;
        Ok(printed(&cols, &rows, front, back, s.duplex)
            .iter()
            .flatten()
            .filter(|&&p| p)
            .count())
    };
    match s.orientation {
        Orientation::Auto => match (count(s.piece.portrait()), count(s.piece.landscape())) {
            (Ok(u), Ok(l)) => Ok(u.min(l)),
            (Ok(n), Err(_)) | (Err(_), Ok(n)) => Ok(n),
            (Err(e), Err(_)) => Err(e),
        },
        o => count(s.piece.oriented(o)),
    }
}

fn grid(
    result: Paper,
    paper: Paper,
    front: &[RectMm],
    back: &[RectMm],
    s: &SheetSettings,
) -> Result<SheetGrid, SheetError> {
    let cols = Axis::new(result.width, paper.width, s)?;
    let rows = Axis::new(result.height, paper.height, s)?;
    let printed = printed(&cols, &rows, front, back, s.duplex);
    let rect = |(x0, x1): (Mm, Mm), (y0, y1): (Mm, Mm)| RectMm::new(x0, y0, x1 - x0, y1 - y0);
    let is = |col: usize, row: usize| row < rows.count && col < cols.count && printed[row][col];

    // Seams numbered sheet by sheet, row by row: right, then bottom.
    let mut right_seam = vec![vec![0u32; cols.count]; rows.count];
    let mut bottom_seam = vec![vec![0u32; cols.count]; rows.count];
    let mut seams = 0;
    for row in 0..rows.count {
        for col in 0..cols.count {
            if !is(col, row) {
                continue;
            }
            if is(col + 1, row) {
                seams += 1;
                right_seam[row][col] = seams;
            }
            if is(col, row + 1) {
                seams += 1;
                bottom_seam[row][col] = seams;
            }
        }
    }

    // The near side of sheet `i` on an axis.
    let near = |axis: &Axis, i: usize, seam: u32| {
        if seam == 0 {
            Edge::Outer { cut: axis.cut(i) }
        } else {
            Edge::Over {
                seam,
                cut: axis.cut(i),
            }
        }
    };
    // The far side of sheet `i` on an axis.
    let far = |axis: &Axis, i: usize, seam: u32| {
        if seam == 0 {
            let cut = if i + 1 == axis.count {
                axis.extent
            } else if axis.duplex {
                // Its back may show up to the strip's end.
                axis.cut(i + 1) + axis.overlap
            } else {
                axis.cut(i + 1)
            };
            Edge::Outer { cut }
        } else {
            let strip_end = axis.cut(i + 1) + axis.overlap;
            Edge::Under {
                seam,
                covered_from: axis.cut(i + 1),
                strip_end,
                cut: axis.duplex.then_some(strip_end),
            }
        }
    };

    let mut sheets = Vec::new();
    for row in 0..rows.count {
        for col in 0..cols.count {
            if !is(col, row) {
                continue;
            }
            let left_seam = if col > 0 { right_seam[row][col - 1] } else { 0 };
            let top_seam = if row > 0 {
                bottom_seam[row - 1][col]
            } else {
                0
            };
            sheets.push(Sheet {
                col,
                row,
                label: format!("{}{}", column_name(col), row + 1),
                printed: rect(cols.printed(col), rows.printed(row)),
                visible_front: rect(cols.visible_front(col), rows.visible_front(row)),
                visible_back: rect(cols.visible_back(col), rows.visible_back(row)),
                edges: Edges {
                    left: near(&cols, col, left_seam),
                    top: near(&rows, row, top_seam),
                    right: far(&cols, col, right_seam[row][col]),
                    bottom: far(&rows, row, bottom_seam[row][col]),
                },
            });
        }
    }
    Ok(SheetGrid {
        paper,
        cols,
        rows,
        sheets,
        seams,
    })
}

/// `rect` (front coordinates of a result area `width` wide) as seen from
/// behind: mirrored left to right. The same function turns back
/// coordinates into front ones.
pub fn mirrored(rect: RectMm, width: Mm) -> RectMm {
    RectMm::new(width - rect.right(), rect.y, rect.w, rect.h)
}

#[cfg(test)]
mod tests;
