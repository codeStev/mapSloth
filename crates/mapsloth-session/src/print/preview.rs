//! The print preview's pictures (ADR-0093): pages of the page model
//! drawn small, map parts from each level's preview bake, marks as lines
//! and texts in millimetres for Slint to draw. Decides nothing: it draws
//! what `application::print` laid out.

use std::{collections::HashMap, fmt::Write, sync::Arc};

use mapsloth_domain::geometry::Point;
use mapsloth_plugin_api::Picture;

use mapsloth_application::{
    ports::DecodedImage,
    print::{
        layout::{Placed, PrintLayout},
        model::{CellRect, Frame, Item, Line, MapImage, Outline, Page, PageKind, PointMm, Text},
        overlay::OverlayLevel,
        paper::{Mm, Paper, RectMm, cells_to_mm},
        sheets::mirrored,
    },
};

/// A level baked for the preview, at `ppc` pixels per cell.
pub(crate) struct LevelImage {
    pub(crate) image: DecodedImage,
    pub(crate) ppc: f64,
}

/// A page drawn for the preview.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Composed {
    /// What the page is ("Sheet 2-C3").
    pub title: String,
    /// Its size.
    pub paper: Paper,
    /// The map parts on white paper.
    pub image: Picture,
    /// The lines on the page.
    pub strokes: Vec<PageStroke>,
    /// The texts on the page.
    pub texts: Vec<PageText>,
    /// The levels on it that can be moved and turned (joined posters).
    pub places: Vec<PagePlace>,
}

/// Where a level lies on a joined poster, in millimetres.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct PagePlace {
    /// Names it in the intents that move and turn it.
    pub level: usize,
    /// Its name.
    pub name: String,
    /// Its top left corner.
    pub corner: PointMm,
    /// Its size as it lies.
    pub size: Paper,
}

/// Where `placed` lie.
pub fn places(placed: &[Placed]) -> Vec<PagePlace> {
    placed
        .iter()
        .map(|p| PagePlace {
            level: p.level.key,
            name: p.level.name.clone(),
            corner: PointMm::new(p.map.x, p.map.y),
            size: Paper::new(p.map.w, p.map.h),
        })
        .collect()
}

/// Lines of one width and grey on a previewed page.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct PageStroke {
    /// SVG path commands, in millimetres.
    pub commands: String,
    /// Their width in millimetres.
    pub width: Mm,
    /// 0 black to 1 white.
    pub gray: f32,
}

/// A text on a previewed page.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct PageText {
    /// Its centre, in millimetres.
    pub center: PointMm,
    /// Its font size in millimetres.
    pub size: Mm,
    /// What it says.
    pub text: String,
    /// 0 black to 1 white.
    pub gray: f32,
    /// Bold.
    pub bold: bool,
}

/// Lines grouped by width and grey, so few paths draw a page.
#[derive(Default)]
struct Strokes(Vec<(String, Mm, f32)>);

impl Strokes {
    fn path(&mut self, width: Mm, gray: f32) -> &mut String {
        let i = match self
            .0
            .iter()
            .position(|(_, w, g)| (w - width).abs() < 1e-6 && (g - gray).abs() < 1e-6)
        {
            Some(i) => i,
            None => {
                self.0.push((String::new(), width, gray));
                self.0.len() - 1
            }
        };
        &mut self.0[i].0
    }

    fn segment(&mut self, a: PointMm, b: PointMm, width: Mm, gray: f32) {
        let _ = write!(
            self.path(width, gray),
            "M{:.2} {:.2}L{:.2} {:.2}",
            a.x,
            a.y,
            b.x,
            b.y
        );
    }

    /// A polyline, dashed if asked (Slint paths have no dashes).
    fn polyline(
        &mut self,
        points: &[PointMm],
        closed: bool,
        width: Mm,
        dash: Option<Mm>,
        gray: f32,
    ) {
        let n = points.len();
        let count = if closed { n } else { n.saturating_sub(1) };
        // Dashes run on across corners.
        let mut phase: Mm = 0.0;
        for i in 0..count {
            let (a, b) = (points[i], points[(i + 1) % n]);
            match dash {
                None => self.segment(a, b, width, gray),
                Some(d) => {
                    // Dashes at whole multiples of the period, so tiny
                    // floating-point steps can never stall the loop.
                    let len = (b.x - a.x).hypot(b.y - a.y);
                    if len < 1e-9 {
                        continue;
                    }
                    let at = |t: f64| {
                        PointMm::new(a.x + (b.x - a.x) * t / len, a.y + (b.y - a.y) * t / len)
                    };
                    let period = 2.0 * d;
                    let offset = phase.rem_euclid(period);
                    let mut k = 0.0;
                    loop {
                        let start = k * period - offset;
                        if start >= len {
                            break;
                        }
                        let (from, to) = (start.max(0.0), (start + d).min(len));
                        if to > from {
                            self.segment(at(from), at(to), width, gray);
                        }
                        k += 1.0;
                    }
                    phase += len;
                }
            }
        }
    }
}

/// The part of segment `a`–`b` inside `r` (Liang–Barsky).
fn clipped(a: PointMm, b: PointMm, r: &RectMm) -> Option<(PointMm, PointMm)> {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    for (p, q) in [
        (-dx, a.x - r.x),
        (dx, r.right() - a.x),
        (-dy, a.y - r.y),
        (dy, r.bottom() - a.y),
    ] {
        if p.abs() < 1e-12 {
            if q < 0.0 {
                return None;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
        }
    }
    (t0 < t1).then(|| {
        (
            PointMm::new(a.x + dx * t0, a.y + dy * t0),
            PointMm::new(a.x + dx * t1, a.y + dy * t1),
        )
    })
}

/// Where level cells are in a map image placed at `rect` (turned or not).
fn cell_at(m: &MapImage, p: PointMm) -> (f64, f64) {
    let u = (p.x - m.rect.x) / m.rect.w;
    let v = (p.y - m.rect.y) / m.rect.h;
    let c = m.cells;
    if m.turned {
        // Turned clockwise: left to right on paper is the level's bottom
        // to top, top to bottom its left to right.
        (c.x + v * c.w, c.y + (1.0 - u) * c.h)
    } else {
        (c.x + u * c.w, c.y + v * c.h)
    }
}

/// The most samples a preview pixel averages, across and down.
const MOST_SAMPLES: u32 = 6;

/// The colour of `level` in the preview pixel around `p`, `size` mm wide:
/// the average of `samples` × `samples` points, so thin lines (the grid)
/// don't get lost where the preview is coarser than the level's image.
fn sampled(
    level: &LevelImage,
    m: &MapImage,
    p: PointMm,
    (samples, size): (u32, f64),
) -> Option<[u8; 4]> {
    let img = &level.image;
    let mut sum = [0u32; 4];
    let mut hits = 0;
    let offset = |i: u32| ((f64::from(i) + 0.5) / f64::from(samples) - 0.5) * size;
    for sy in 0..samples {
        for sx in 0..samples {
            let (cx, cy) = cell_at(m, PointMm::new(p.x + offset(sx), p.y + offset(sy)));
            let (ix, iy) = ((cx * level.ppc).floor(), (cy * level.ppc).floor());
            if ix < 0.0 || iy < 0.0 || ix >= f64::from(img.width) || iy >= f64::from(img.height) {
                continue;
            }
            let from = ((iy as u32 * img.width + ix as u32) * 4) as usize;
            for (s, c) in sum.iter_mut().zip(&img.rgba[from..from + 4]) {
                *s += u32::from(*c);
            }
            hits += 1;
        }
    }
    (hits > 0).then(|| sum.map(|s| (s / hits) as u8))
}

/// `page` drawn at `px_per_mm`, map parts from `levels`.
pub fn compose(
    page: &Page,
    title: String,
    levels: &HashMap<usize, LevelImage>,
    px_per_mm: f64,
) -> Composed {
    let w = ((page.paper.width * px_per_mm).round() as u32).max(1);
    let h = ((page.paper.height * px_per_mm).round() as u32).max(1);
    let mut rgba = vec![255u8; (w * h * 4) as usize];
    let mut strokes = Strokes::default();
    let mut texts = Vec::new();
    for item in &page.items {
        match item {
            Item::Map(m) => {
                let Some(level) = levels.get(&m.level) else {
                    continue;
                };
                let finer = level.ppc / (m.cell() * px_per_mm);
                let samples = (finer.ceil() as u32).clamp(1, MOST_SAMPLES);
                let x0 = (m.clip.x * px_per_mm).floor().max(0.0) as u32;
                let y0 = (m.clip.y * px_per_mm).floor().max(0.0) as u32;
                let x1 = ((m.clip.right() * px_per_mm).ceil() as u32).min(w);
                let y1 = ((m.clip.bottom() * px_per_mm).ceil() as u32).min(h);
                for y in y0..y1 {
                    for x in x0..x1 {
                        let p = PointMm::new(
                            (f64::from(x) + 0.5) / px_per_mm,
                            (f64::from(y) + 0.5) / px_per_mm,
                        );
                        if p.x < m.clip.x
                            || p.y < m.clip.y
                            || p.x > m.clip.right()
                            || p.y > m.clip.bottom()
                        {
                            continue;
                        }
                        if let Some(px) = sampled(level, m, p, (samples, 1.0 / px_per_mm)) {
                            let to = ((y * w + x) * 4) as usize;
                            rgba[to..to + 4].copy_from_slice(&px);
                        }
                    }
                }
            }
            Item::Name(t) | Item::Text(t) => {
                // Clipped names show only on the sheet holding their middle.
                if t.clip.is_none_or(|c| {
                    t.center.x >= c.x
                        && t.center.x <= c.right()
                        && t.center.y >= c.y
                        && t.center.y <= c.bottom()
                }) {
                    texts.push(PageText {
                        center: t.center,
                        size: t.size,
                        text: t.text.clone(),
                        gray: t.gray,
                        bold: t.bold,
                    });
                }
            }
            Item::Line(Line {
                from,
                to,
                width,
                dash,
                gray,
            }) => strokes.polyline(&[*from, *to], false, *width, *dash, *gray),
            Item::Frame(Frame {
                rect,
                width,
                dash,
                gray,
            }) => {
                let corners = [
                    PointMm::new(rect.x, rect.y),
                    PointMm::new(rect.right(), rect.y),
                    PointMm::new(rect.right(), rect.bottom()),
                    PointMm::new(rect.x, rect.bottom()),
                ];
                strokes.polyline(&corners, true, *width, *dash, *gray);
            }
            Item::Outline(Outline {
                rings,
                width,
                dash,
                gray,
            }) => {
                for ring in rings {
                    strokes.polyline(ring, true, *width, *dash, *gray);
                }
            }
            Item::Hatch(hatch) => {
                let r = hatch.rect;
                let mut t = -r.h;
                while t < r.w {
                    let a = PointMm::new(r.x + t, r.bottom());
                    let b = PointMm::new(r.x + t + r.h, r.y);
                    if let Some((a, b)) = clipped(a, b, &r) {
                        strokes.segment(a, b, 0.2, hatch.gray);
                    }
                    t += hatch.spacing.max(0.5);
                }
            }
        }
    }
    Composed {
        title,
        paper: page.paper,
        image: Picture(Arc::new(DecodedImage {
            width: w,
            height: h,
            rgba,
        })),
        strokes: strokes
            .0
            .into_iter()
            .map(|(commands, width, gray)| PageStroke {
                commands,
                width,
                gray,
            })
            .collect(),
        texts,
        places: Vec::new(),
    }
}

/// A page title for the sheets view.
pub fn title(page: &Page, sheet_labels: &[String]) -> String {
    match page.kind {
        PageKind::Cover => "Cover".into(),
        PageKind::DuplexTest => "Duplex test".into(),
        PageKind::Blank => "Blank".into(),
        PageKind::Front(i) => sheet_labels.get(i).cloned().unwrap_or_default(),
        PageKind::Back(i) => format!("{} back", sheet_labels.get(i).cloned().unwrap_or_default()),
        PageKind::OverlayCover(i) => format!("Overlay cover {}", i + 1),
        PageKind::Overlay(i) => format!("Overlay sheet {}", i + 1),
    }
}

fn text(x: Mm, y: Mm, size: Mm, t: impl Into<String>, gray: f32) -> Item {
    Item::Text(Text {
        center: PointMm::new(x, y),
        size,
        text: t.into(),
        gray,
        bold: true,
        clip: None,
    })
}

/// A poster's side as it looks glued together: its levels, the sheets'
/// edges faintly, their labels and (front) the seam numbers. The back is
/// shown as seen from behind.
pub fn joined(layout: &PrintLayout, back: bool) -> Page {
    let r = layout.result;
    let size = (r.width.max(r.height) / 70.0).max(6.0);
    let mut items = Vec::new();
    let placed = if back { &layout.back } else { &layout.front };
    for p in placed {
        let cells = CellRect {
            x: 0.0,
            y: 0.0,
            w: p.level.width,
            h: p.level.height,
        };
        items.push(Item::Map(MapImage {
            level: p.level.key,
            cells,
            turned: p.turned,
            rect: p.map,
            clip: p.map,
        }));
        if let Some(n) = p.name {
            items.push(text(
                n.x + n.w / 2.0,
                n.y + n.h / 2.0,
                6.0,
                p.level.name.clone(),
                0.0,
            ));
        }
    }
    for sheet in &layout.grid.sheets {
        let vis = if back {
            mirrored(sheet.visible_back, r.width)
        } else {
            sheet.visible_front
        };
        items.push(Item::Frame(Frame {
            rect: vis,
            width: 0.6,
            dash: Some(size / 2.0),
            gray: 0.35,
        }));
        items.push(text(
            vis.x + size * 1.4,
            vis.y + size,
            size * 0.8,
            sheet.label.clone(),
            0.2,
        ));
        if !back {
            for (right, e) in [(true, sheet.edges.right), (false, sheet.edges.bottom)] {
                if let Some(seam) = e.seam() {
                    let (x, y) = if right {
                        (vis.right(), vis.y + vis.h / 2.0)
                    } else {
                        (vis.x + vis.w / 2.0, vis.bottom())
                    };
                    items.push(text(x, y, size, seam.to_string(), 0.0));
                }
            }
        }
    }
    Page {
        paper: r,
        kind: PageKind::Cover,
        upside_down: false,
        offset: PointMm::default(),
        items,
    }
}

/// An overlay shown on its base level: its pieces where they lie, with
/// their cut lines.
pub fn overlay_on_base(o: &OverlayLevel) -> Page {
    let paper = Paper::new(cells_to_mm(o.base_width), cells_to_mm(o.base_height));
    let mut items = vec![Item::Frame(Frame {
        rect: RectMm::new(0.0, 0.0, paper.width, paper.height),
        width: 0.6,
        dash: None,
        gray: 0.4,
    })];
    let mm = |p: &Point| PointMm::new(cells_to_mm(p.x), cells_to_mm(p.y));
    for (i, piece) in o.pieces.iter().enumerate() {
        let b = piece.bounds;
        let rect = RectMm::new(
            cells_to_mm(b.x),
            cells_to_mm(b.y),
            cells_to_mm(b.w),
            cells_to_mm(b.h),
        );
        items.push(Item::Map(MapImage {
            level: o.key,
            cells: b,
            turned: false,
            rect,
            clip: rect,
        }));
        items.push(Item::Outline(Outline {
            rings: piece
                .rings
                .iter()
                .map(|r| r.iter().map(mm).collect())
                .collect(),
            width: 0.6,
            dash: Some(4.0),
            gray: 0.0,
        }));
        items.push(text(
            rect.x + rect.w / 2.0,
            rect.y + rect.h / 2.0,
            8.0,
            (i + 1).to_string(),
            0.0,
        ));
    }
    Page {
        paper,
        kind: PageKind::OverlayCover(0),
        upside_down: false,
        offset: PointMm::default(),
        items,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(colour: [u8; 4]) -> HashMap<usize, LevelImage> {
        // A 2 × 1 cell level at 2 px per cell: left half `colour`, right black.
        let mut rgba = Vec::new();
        for _ in 0..2 {
            for x in 0..4 {
                rgba.extend_from_slice(if x < 2 { &colour } else { &[0, 0, 0, 255] });
            }
        }
        HashMap::from([(
            0,
            LevelImage {
                image: DecodedImage {
                    width: 4,
                    height: 2,
                    rgba,
                },
                ppc: 2.0,
            },
        )])
    }

    fn page(turned: bool) -> Page {
        let rect = if turned {
            RectMm::new(0.0, 0.0, 25.4, 50.8)
        } else {
            RectMm::new(0.0, 0.0, 50.8, 25.4)
        };
        Page {
            paper: Paper::new(60.0, 60.0),
            kind: PageKind::Front(0),
            upside_down: false,
            offset: PointMm::default(),
            items: vec![Item::Map(MapImage {
                level: 0,
                cells: CellRect {
                    x: 0.0,
                    y: 0.0,
                    w: 2.0,
                    h: 1.0,
                },
                turned,
                rect,
                clip: rect,
            })],
        }
    }

    fn px(c: &Composed, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * c.image.0.width + x) * 4) as usize;
        c.image.0.rgba[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn map_parts_land_where_the_page_puts_them() {
        let red = [200, 0, 0, 255];
        let c = compose(&page(false), "A1".into(), &level(red), 1.0);
        assert_eq!(px(&c, 10, 10), red, "left cell");
        assert_eq!(px(&c, 40, 10), [0, 0, 0, 255], "right cell");
        assert_eq!(px(&c, 55, 55), [255, 255, 255, 255], "paper");
    }

    #[test]
    fn thin_lines_show_in_a_coarse_preview() {
        // Every fourth column of a 4 × 1 cell level at 4 px per cell is
        // black; the preview has one pixel per cell.
        let columns = (0..64).map(|i| if i % 4 == 1 { 0u8 } else { 255 });
        let image = DecodedImage {
            width: 16,
            height: 4,
            rgba: columns.flat_map(|v| [v, v, v, 255]).collect(),
        };
        let levels = HashMap::from([(0, LevelImage { image, ppc: 4.0 })]);
        let mut page = page(false);
        let rect = RectMm::new(0.0, 0.0, 4.0, 1.0);
        page.items = vec![Item::Map(MapImage {
            level: 0,
            cells: CellRect {
                x: 0.0,
                y: 0.0,
                w: 4.0,
                h: 1.0,
            },
            turned: false,
            rect,
            clip: rect,
        })];
        let c = compose(&page, "A1".into(), &levels, 1.0);
        for x in 0..4 {
            assert_eq!(px(&c, x, 0), [191, 191, 191, 255]);
        }
    }

    #[test]
    fn turned_parts_are_turned_clockwise() {
        let red = [200, 0, 0, 255];
        let c = compose(&page(true), "A1".into(), &level(red), 1.0);
        // The level's left cell is now on top.
        assert_eq!(px(&c, 10, 10), red);
        assert_eq!(px(&c, 10, 40), [0, 0, 0, 255]);
    }

    #[test]
    fn dashes_are_split_into_segments() {
        let mut s = Strokes::default();
        s.polyline(
            &[PointMm::new(0.0, 0.0), PointMm::new(10.0, 0.0)],
            false,
            0.25,
            Some(2.0),
            0.0,
        );
        assert_eq!(s.0.len(), 1);
        assert_eq!(s.0[0].0.matches('M').count(), 3, "{}", s.0[0].0);
    }

    #[test]
    fn long_dashed_outlines_end() {
        // A frame far from the origin: tiny floating-point steps once
        // stalled the dash loop for good.
        let mut s = Strokes::default();
        let ring = [
            PointMm::new(1000.3, 700.7),
            PointMm::new(2189.1, 700.7),
            PointMm::new(2189.1, 1541.9),
            PointMm::new(1000.3, 1541.9),
        ];
        s.polyline(&ring, true, 0.6, Some(8.495), 0.35);
        let dashes = s.0[0].0.matches('M').count();
        let perimeter = 2.0 * (1188.8 + 841.2);
        assert!(
            (dashes as f64 - perimeter / (2.0 * 8.495)).abs() < 6.0,
            "{dashes}"
        );
    }

    #[test]
    fn hatch_lines_stay_in_their_rectangle() {
        let r = RectMm::new(0.0, 0.0, 10.0, 4.0);
        assert!(clipped(PointMm::new(-6.0, 4.0), PointMm::new(-2.0, 0.0), &r).is_none());
        let (a, b) = clipped(PointMm::new(-2.0, 4.0), PointMm::new(2.0, 0.0), &r).unwrap();
        assert!(
            (a.x - 0.0).abs() < 1e-9 && (a.y - 2.0).abs() < 1e-9,
            "{a:?}"
        );
        assert_eq!(b, PointMm::new(2.0, 0.0));
    }
}
