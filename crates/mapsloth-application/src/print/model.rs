//! The page model (ADR-0091): what each printed page holds, in
//! millimetres from the page's top left corner. Print writers and the
//! preview draw it as it is; they decide nothing.

use super::paper::{MM_PER_CELL, Mm, Paper, RectMm};

/// A point on paper.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PointMm {
    /// From the left.
    pub x: Mm,
    /// From the top.
    pub y: Mm,
}

impl PointMm {
    /// A point.
    pub const fn new(x: Mm, y: Mm) -> Self {
        Self { x, y }
    }
}

/// A rectangle of a level in grid cells.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CellRect {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width.
    pub w: f64,
    /// Height.
    pub h: f64,
}

/// A part of a level, to be baked and placed.
#[derive(Debug, Clone, PartialEq)]
pub struct MapImage {
    /// The caller's key of the level (see [`super::layout::PrintLevel`]).
    pub level: usize,
    /// Which cells of it.
    pub cells: CellRect,
    /// Drawn turned by 90° clockwise.
    pub turned: bool,
    /// Where the cells go on the page (after turning).
    pub rect: RectMm,
    /// What of `rect` is drawn.
    pub clip: RectMm,
}

impl MapImage {
    /// How large one cell is on the page (an inch if it says nothing).
    pub fn cell(&self) -> Mm {
        let across = if self.turned {
            self.cells.h
        } else {
            self.cells.w
        };
        let cell = self.rect.w / across;
        if cell.is_finite() && cell > 0.0 {
            cell
        } else {
            MM_PER_CELL
        }
    }
}

/// A straight line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    /// Start.
    pub from: PointMm,
    /// End.
    pub to: PointMm,
    /// Stroke width.
    pub width: Mm,
    /// Dash length (dashes and gaps alike), or solid.
    pub dash: Option<Mm>,
    /// Grey level, 0 black to 1 white.
    pub gray: f32,
}

/// A line of text, centred on `center`.
#[derive(Debug, Clone, PartialEq)]
pub struct Text {
    /// Its centre.
    pub center: PointMm,
    /// Its height (the font size).
    pub size: Mm,
    /// What it says (Latin-1; other characters print as `?`).
    pub text: String,
    /// Grey level, 0 black to 1 white.
    pub gray: f32,
    /// Bold.
    pub bold: bool,
    /// Only this part of it is drawn.
    pub clip: Option<RectMm>,
}

impl Text {
    /// A rough box around it: wide enough for Helvetica, so a check
    /// against it errs on the safe side.
    pub fn bounds(&self) -> RectMm {
        let w = self.size * 0.62 * self.text.chars().count() as f64;
        RectMm::new(
            self.center.x - w / 2.0,
            self.center.y - self.size / 2.0,
            w,
            self.size,
        )
    }
}

/// Thin diagonal lines over a rectangle: where glue goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hatch {
    /// The area.
    pub rect: RectMm,
    /// Distance between the lines.
    pub spacing: Mm,
    /// Grey level, 0 black to 1 white.
    pub gray: f32,
}

/// The outline of a rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// The rectangle.
    pub rect: RectMm,
    /// Stroke width.
    pub width: Mm,
    /// Dash length, or solid.
    pub dash: Option<Mm>,
    /// Grey level, 0 black to 1 white.
    pub gray: f32,
}

/// Closed outlines (an overlay piece's cut line, a diagram's shape).
#[derive(Debug, Clone, PartialEq)]
pub struct Outline {
    /// The rings, each closed.
    pub rings: Vec<Vec<PointMm>>,
    /// Stroke width.
    pub width: Mm,
    /// Dash length, or solid.
    pub dash: Option<Mm>,
    /// Grey level, 0 black to 1 white.
    pub gray: f32,
}

/// Something on a page.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    /// A baked part of a level.
    Map(MapImage),
    /// A level's name on the poster (content, not a mark).
    Name(Text),
    /// A line (cut lines, scale bars, crosses).
    Line(Line),
    /// A text mark (seam numbers, labels, explanations).
    Text(Text),
    /// A glue area.
    Hatch(Hatch),
    /// A rectangle outline (diagrams).
    Frame(Frame),
    /// Closed outlines (cut lines of overlay pieces, diagrams).
    Outline(Outline),
}

impl Item {
    /// The area it may draw on.
    pub fn bounds(&self) -> RectMm {
        match self {
            Item::Map(m) => m.clip,
            Item::Name(t) | Item::Text(t) => t.bounds(),
            Item::Line(l) => {
                let (x0, x1) = (l.from.x.min(l.to.x), l.from.x.max(l.to.x));
                let (y0, y1) = (l.from.y.min(l.to.y), l.from.y.max(l.to.y));
                let h = l.width / 2.0;
                RectMm::new(x0 - h, y0 - h, x1 - x0 + l.width, y1 - y0 + l.width)
            }
            Item::Hatch(h) => h.rect,
            Item::Outline(o) => {
                let points = || o.rings.iter().flatten();
                let x0 = points().map(|p| p.x).fold(Mm::INFINITY, Mm::min);
                let x1 = points().map(|p| p.x).fold(Mm::NEG_INFINITY, Mm::max);
                let y0 = points().map(|p| p.y).fold(Mm::INFINITY, Mm::min);
                let y1 = points().map(|p| p.y).fold(Mm::NEG_INFINITY, Mm::max);
                if x0 > x1 {
                    return RectMm::default();
                }
                let h = o.width / 2.0;
                RectMm::new(x0 - h, y0 - h, x1 - x0 + o.width, y1 - y0 + o.width)
            }
            Item::Frame(f) => {
                let h = f.width / 2.0;
                RectMm::new(
                    f.rect.x - h,
                    f.rect.y - h,
                    f.rect.w + f.width,
                    f.rect.h + f.width,
                )
            }
        }
    }

    /// Whether it is a mark (everything but the map and level names),
    /// which must never show on the glued poster.
    pub fn is_mark(&self) -> bool {
        !matches!(self, Item::Map(_) | Item::Name(_))
    }

    /// The same item moved by `(dx, dy)`.
    pub fn moved(&self, dx: Mm, dy: Mm) -> Item {
        self.mapped(&|p: PointMm| PointMm::new(p.x + dx, p.y + dy))
    }

    /// The same item mirrored left to right: `x` becomes `axis − x`
    /// (texts and images keep reading left to right).
    pub fn mirrored(&self, axis: Mm) -> Item {
        self.mapped(&|p: PointMm| PointMm::new(axis - p.x, p.y))
    }

    fn mapped(&self, f: &dyn Fn(PointMm) -> PointMm) -> Item {
        let rect = |r: RectMm| {
            let a = f(PointMm::new(r.x, r.y));
            let b = f(PointMm::new(r.right(), r.bottom()));
            RectMm::new(
                a.x.min(b.x),
                a.y.min(b.y),
                (b.x - a.x).abs(),
                (b.y - a.y).abs(),
            )
        };
        let text = |t: &Text| Text {
            center: f(t.center),
            clip: t.clip.map(rect),
            ..t.clone()
        };
        match self {
            Item::Map(m) => Item::Map(MapImage {
                rect: rect(m.rect),
                clip: rect(m.clip),
                ..m.clone()
            }),
            Item::Name(t) => Item::Name(text(t)),
            Item::Text(t) => Item::Text(text(t)),
            Item::Line(l) => Item::Line(Line {
                from: f(l.from),
                to: f(l.to),
                ..*l
            }),
            Item::Hatch(h) => Item::Hatch(Hatch {
                rect: rect(h.rect),
                ..*h
            }),
            Item::Frame(fr) => Item::Frame(Frame {
                rect: rect(fr.rect),
                ..*fr
            }),
            Item::Outline(o) => Item::Outline(Outline {
                rings: o
                    .rings
                    .iter()
                    .map(|r| r.iter().map(|p| f(*p)).collect())
                    .collect(),
                ..o.clone()
            }),
        }
    }
}

/// What a page is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageKind {
    /// The cover page: assembly diagram, settings, calibration.
    Cover,
    /// The cover page's back: the duplex test.
    DuplexTest,
    /// Nothing: the back of a one-sided page in a double-sided print.
    Blank,
    /// The front of the sheet with this index in the sheet grid.
    Front(usize),
    /// The back of the sheet with this index in the sheet grid.
    Back(usize),
    /// The cover page of an overlay: where its pieces go.
    OverlayCover(usize),
    /// A sheet of overlay pieces (or of a large piece split into sheets),
    /// numbered from 0 over all overlays.
    Overlay(usize),
}

/// One printed page.
#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    /// Its paper, turned as printed.
    pub paper: Paper,
    /// What it is.
    pub kind: PageKind,
    /// Turned by 180° when written (a back page, depending on how the
    /// printer flips the paper).
    pub upside_down: bool,
    /// Moved by this much when written (a back page, to correct a printer
    /// that shifts the back), applied before turning.
    pub offset: PointMm,
    /// What is on it, in drawing order.
    pub items: Vec<Item>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(x: Mm) -> Item {
        Item::Text(Text {
            center: PointMm::new(x, 10.0),
            size: 4.0,
            text: "12".into(),
            gray: 0.0,
            bold: false,
            clip: None,
        })
    }

    #[test]
    fn mirroring_keeps_sizes_and_moves_positions() {
        let hatch = Item::Hatch(Hatch {
            rect: RectMm::new(10.0, 5.0, 20.0, 30.0),
            spacing: 2.0,
            gray: 0.8,
        });
        assert_eq!(
            hatch.mirrored(100.0).bounds(),
            RectMm::new(70.0, 5.0, 20.0, 30.0)
        );
        assert_eq!(text(10.0).mirrored(100.0).bounds().w, text(10.0).bounds().w);
        assert_eq!(text(10.0).moved(5.0, 1.0), {
            let Item::Text(mut t) = text(15.0) else {
                unreachable!()
            };
            t.center.y = 11.0;
            Item::Text(t)
        });
    }

    #[test]
    fn only_marks_must_stay_hidden() {
        assert!(text(0.0).is_mark());
        let Item::Text(t) = text(0.0) else {
            unreachable!()
        };
        assert!(!Item::Name(t).is_mark());
    }
}
