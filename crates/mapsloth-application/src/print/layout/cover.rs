//! The pages around a poster's sheets: the cover (settings, calibration,
//! assembly diagram) and the duplex test.

use super::super::{
    model::{Frame, Hatch, Item, Line, Page, PageKind, PointMm, Text},
    paper::{MM_PER_CELL, Mm, Paper, RectMm},
    sheets::{SheetGrid, mirrored},
};
use super::{Placed, PrintLayout, PrintSettings, cell_text};

/// The duplex test's crosses: how far in from the page's corners, how large.
const TEST_INSET: Mm = 12.0;
const TEST_CROSS: Mm = 4.0;
/// The size of the cover's running text.
const TEXT_SIZE: Mm = 3.2;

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
pub(super) fn duplex_test(paper: Paper, front: bool) -> Vec<Item> {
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

/// The cover page: settings, calibration, assembly diagram.
pub(super) fn cover(l: &PrintLayout, s: &PrintSettings) -> Page {
    let paper = l.grid.paper;
    let m = s.sheets.margin + 2.0 * TEST_INSET;
    let (mut items, y) = heading(l, m + 6.0);
    let y = y + 10.0;
    items.extend(calibration(paper, m, y));
    items.extend(diagrams(l, m, y + MM_PER_CELL + 4.0));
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

/// The title from `y` down, what is printed and how, and where its last
/// line is.
fn heading(l: &PrintLayout, mut y: Mm) -> (Vec<Item>, Mm) {
    let paper = l.grid.paper;
    let cx = paper.width / 2.0;
    let title = match l.number {
        Some((n, of)) => format!("MapSloth poster {n} of {of}"),
        None => "MapSloth poster".to_string(),
    };
    let mut items = vec![text(cx, y, 7.0, title, true)];
    y += 9.0;
    let result = format!(
        "Result {} ({:.0} × {:.0} mm) · 1 square = {} mm",
        l.result_name,
        l.result.width,
        l.result.height,
        cell_text(l.cell()),
    );
    items.push(text(cx, y, TEXT_SIZE, result, false));
    y += 5.0;
    let sheets = format!(
        "{} sheets of {:.0} × {:.0} mm{}",
        l.grid.sheets.len(),
        paper.width,
        paper.height,
        if l.duplex() {
            ", printed on both sides"
        } else {
            ""
        }
    );
    items.push(text(cx, y, TEXT_SIZE, sheets, false));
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
            TEXT_SIZE,
            "Use paper of 120–160 g/m², so the back doesn't show through.",
            false,
        ));
    }
    (items, y)
}

/// A 100 mm bar at `y` with centimetre ticks and, where it fits beside
/// it, a 1-inch square; `m` is the page's margin.
fn calibration(paper: Paper, m: Mm, y: Mm) -> Vec<Item> {
    let mut items = vec![line(m, y, m + 100.0, y, 0.4)];
    for i in 0..=10 {
        let x = m + 10.0 * f64::from(i);
        let tick = if i % 5 == 0 { 4.0 } else { 2.0 };
        items.push(line(x, y - tick, x, y, 0.3));
    }
    items.push(text(m + 50.0, y + 4.5, TEXT_SIZE, "100 mm", false));
    // Beside the bar, hanging down from it.
    let sq = RectMm::new(m + 115.0, y - 4.0, MM_PER_CELL, MM_PER_CELL);
    if sq.right() < paper.width - m {
        items.push(frame(sq, 0.4, None, 0.0));
        let below = sq.bottom() + 4.5;
        items.push(text(sq.x + sq.w / 2.0, below, TEXT_SIZE, "1 inch", false));
    }
    items
}

/// A result area drawn small: where it starts on the page, and the scale.
struct Diagram {
    x: Mm,
    y: Mm,
    scale: f64,
}

impl Diagram {
    fn rect(&self, r: RectMm) -> RectMm {
        let k = self.scale;
        RectMm::new(self.x + r.x * k, self.y + r.y * k, r.w * k, r.h * k)
    }
}

/// The assembly diagrams from `y` down: the front, and the back seen from
/// behind.
fn diagrams(l: &PrintLayout, m: Mm, mut y: Mm) -> Vec<Item> {
    let paper = l.grid.paper;
    let result = l.result;
    let sides: &[bool] = if l.duplex() { &[false, true] } else { &[false] };
    let area_h = (paper.height - m - y) / sides.len() as f64 - 8.0;
    let area_w = paper.width - 2.0 * m;
    let scale = (area_w / result.width).min(area_h / result.height);
    let mut items = Vec::new();
    for &back in sides {
        let (title, placed) = if back {
            ("Back (seen from behind)", &l.back)
        } else {
            ("Front", &l.front)
        };
        items.push(text(paper.width / 2.0, y + 2.0, 3.5, title, true));
        let to = Diagram {
            x: (paper.width - result.width * scale) / 2.0,
            y: y + 6.0,
            scale,
        };
        let outline = to.rect(RectMm::new(0.0, 0.0, result.width, result.height));
        items.push(frame(outline, 0.3, None, 0.0));
        items.extend(levels_on(&to, placed));
        items.extend(sheets_on(&to, &l.grid, back.then_some(result.width)));
        y = outline.bottom() + 4.0;
    }
    items
}

/// The levels on a diagram, hatched and named.
fn levels_on(to: &Diagram, placed: &[Placed]) -> Vec<Item> {
    placed
        .iter()
        .flat_map(|p| {
            let r = to.rect(p.map);
            let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
            [
                Item::Hatch(Hatch {
                    rect: r,
                    spacing: 2.0,
                    gray: 0.85,
                }),
                frame(r, 0.2, None, 0.4),
                text(cx, cy, 3.0, p.level.name.clone(), false),
            ]
        })
        .collect()
}

/// The sheets on a diagram, labelled, and on the front with the seams'
/// numbers. `mirror`: the result's width for the back, seen from behind.
fn sheets_on(to: &Diagram, grid: &SheetGrid, mirror: Option<Mm>) -> Vec<Item> {
    let mut items = Vec::new();
    for sheet in &grid.sheets {
        let r = to.rect(match mirror {
            Some(width) => mirrored(sheet.visible_back, width),
            None => sheet.visible_front,
        });
        items.push(frame(r, 0.2, Some(1.0), 0.2));
        items.push(text(r.x + 3.5, r.y + 2.5, 2.2, sheet.label.clone(), true));
        if mirror.is_some() {
            continue;
        }
        for (edge, x, y) in [
            (sheet.edges.right, r.right(), r.y + r.h / 2.0),
            (sheet.edges.bottom, r.x + r.w / 2.0, r.bottom()),
        ] {
            if let Some(seam) = edge.seam() {
                items.push(text(x, y, 2.4, seam.to_string(), false));
            }
        }
    }
    items
}
