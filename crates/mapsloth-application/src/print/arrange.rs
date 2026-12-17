//! Arranging a side's levels on the result area (ADR-0091): largest first,
//! in rows, one inch apart, turned by 90° when that fits better. Layout
//! picks among the [`candidates`] the one needing the fewest sheets
//! (ADR-0094).

use super::paper::{MM_PER_CELL, Mm, Orientation, Paper, RectMm};

/// The space between two levels on the poster.
pub const GAP: Mm = MM_PER_CELL;

/// Up to this many turnable items every combination of turns is tried;
/// above it, an item is only turned when it is too wide otherwise.
const EXHAUSTIVE: usize = 10;

/// Something to place: a level's map of `w` × `h` (its name goes in the
/// gap around it).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Item {
    /// Width.
    pub w: Mm,
    /// Height.
    pub h: Mm,
    /// Whether it may be turned by 90°.
    pub turnable: bool,
}

/// Where an item ended up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// The index of the item in the list given.
    pub item: usize,
    /// Where it lies on the result area (its size after turning).
    pub rect: RectMm,
    /// Turned by 90° (clockwise).
    pub turned: bool,
}

/// Items laid out on an area.
#[derive(Debug, Clone, PartialEq)]
pub struct Arrangement {
    /// One per item, in the order they were placed.
    pub placements: Vec<Placement>,
    /// The size of all of them together, from the area's top left corner.
    pub width: Mm,
    /// See `width`.
    pub height: Mm,
}

impl Arrangement {
    /// How many items are turned.
    pub fn turned(&self) -> usize {
        self.placements.iter().filter(|p| p.turned).count()
    }

    /// Whether everything lies within `area`.
    pub fn fits(&self, area: Paper) -> bool {
        const EPS: Mm = 1e-6;
        self.width <= area.width + EPS && self.height <= area.height + EPS
    }
}

/// `items` arranged on `area`: the arrangement that fits with the least
/// height, or, if none fits, the one that overflows least (its size then
/// says how large the area would have to be). Empty for no items.
pub fn arrange(items: &[Item], area: Paper) -> Arrangement {
    let mut best: Option<(Arrangement, bool, Mm)> = None;
    for a in candidates(items, area) {
        let fits = a.fits(area);
        let score = if fits {
            a.turned() as f64 * 1e6 + a.height + a.width * 1e-6
        } else {
            a.width.max(area.width) * a.height.max(area.height)
        };
        let better = match &best {
            None => true,
            Some((_, best_fits, best_score)) => {
                (fits && !best_fits) || (fits == *best_fits && score < *best_score - 1e-9)
            }
        };
        if better {
            best = Some((a, fits, score));
        }
    }
    best.map(|(a, _, _)| a).unwrap_or(Arrangement {
        placements: Vec::new(),
        width: 0.0,
        height: 0.0,
    })
}

/// Every arrangement of `items` on `area`'s width worth considering, one
/// per combination of turns (up to [`EXHAUSTIVE`] turnable items; above,
/// only items too wide otherwise are turned), fitting or not.
pub fn candidates(items: &[Item], area: Paper) -> Vec<Arrangement> {
    let turnable: Vec<usize> = (0..items.len()).filter(|&i| items[i].turnable).collect();
    if turnable.len() <= EXHAUSTIVE {
        (0u32..(1 << turnable.len()))
            .map(|mask| {
                let mut turned = vec![false; items.len()];
                for (bit, &i) in turnable.iter().enumerate() {
                    turned[i] = mask & (1 << bit) != 0;
                }
                shelves(items, &turned, area.width)
            })
            .collect()
    } else {
        let turned: Vec<bool> = items
            .iter()
            .map(|it| it.turnable && it.w > area.width && it.h <= area.width)
            .collect();
        vec![shelves(items, &turned, area.width)]
    }
}

/// Shelf packing: tallest first, left to right, a new row when the next
/// one doesn't fit into `width` any more.
fn shelves(items: &[Item], turned: &[bool], width: Mm) -> Arrangement {
    let size = |i: usize| {
        if turned[i] {
            (items[i].h, items[i].w)
        } else {
            (items[i].w, items[i].h)
        }
    };
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_by(|&a, &b| size(b).1.total_cmp(&size(a).1).then(a.cmp(&b)));
    let (mut x, mut y, mut row_h) = (0.0_f64, 0.0_f64, 0.0_f64);
    let (mut used_w, mut used_h) = (0.0_f64, 0.0_f64);
    let mut placements = Vec::with_capacity(items.len());
    for i in order {
        let (w, h) = size(i);
        if x > 0.0 && x + w > width + 1e-6 {
            y += row_h + GAP;
            x = 0.0;
            row_h = 0.0;
        }
        placements.push(Placement {
            item: i,
            rect: RectMm::new(x, y, w, h),
            turned: turned[i],
        });
        used_w = used_w.max(x + w);
        used_h = used_h.max(y + h);
        row_h = row_h.max(h);
        x += w + GAP;
    }
    Arrangement {
        placements,
        width: used_w,
        height: used_h,
    }
}

/// The smallest of `candidates` (by area, either way round unless
/// `orientation` fixes it) on which `items` fit, with the paper turned as
/// used; `None` if none is large enough.
pub fn smallest_fitting(
    items: &[Item],
    candidates: &[Paper],
    orientation: Orientation,
) -> Option<(Paper, Arrangement)> {
    let mut sorted: Vec<Paper> = candidates.to_vec();
    sorted.sort_by(|a, b| a.area().total_cmp(&b.area()));
    for paper in sorted {
        let turns = match orientation {
            Orientation::Auto => vec![Orientation::Portrait, Orientation::Landscape],
            fixed => vec![fixed],
        };
        for o in turns {
            let p = paper.oriented(o);
            let a = arrange(items, p);
            if a.fits(p) {
                return Some((p, a));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::print::paper::PaperSize;

    fn item(w: Mm, h: Mm) -> Item {
        Item {
            w,
            h,
            turnable: true,
        }
    }

    #[test]
    fn nothing_to_arrange() {
        let a = arrange(&[], PaperSize::A0.paper());
        assert!(a.placements.is_empty());
        assert!(a.fits(PaperSize::A0.paper()));
    }

    #[test]
    fn two_levels_side_by_side_one_inch_apart() {
        let fixed = Item {
            turnable: false,
            ..item(300.0, 400.0)
        };
        let a = arrange(&[fixed, fixed], PaperSize::A0.paper());
        assert!(a.fits(PaperSize::A0.paper()));
        let xs: Vec<Mm> = a.placements.iter().map(|p| p.rect.x).collect();
        assert_eq!(xs, vec![0.0, 300.0 + GAP]);
        assert!(a.placements.iter().all(|p| p.rect.y == 0.0));
    }

    #[test]
    fn a_level_too_wide_is_turned() {
        // 1000 wide doesn't fit A0 portrait (841), 1000 high does.
        let a = arrange(&[item(1000.0, 600.0)], PaperSize::A0.paper());
        assert!(a.fits(PaperSize::A0.paper()));
        assert!(a.placements[0].turned);
        assert_eq!(a.placements[0].rect, RectMm::new(0.0, 0.0, 600.0, 1000.0));
    }

    #[test]
    fn unturnable_levels_stay_and_report_the_size_they_need() {
        let it = Item {
            w: 1000.0,
            h: 600.0,
            turnable: false,
        };
        let a = arrange(&[it], PaperSize::A0.paper());
        assert!(!a.fits(PaperSize::A0.paper()));
        assert!(!a.placements[0].turned);
        assert_eq!((a.width, a.height), (1000.0, 600.0));
    }

    #[test]
    fn rows_wrap_and_never_overlap() {
        let items: Vec<Item> = (0..7)
            .map(|i| item(200.0 + 10.0 * i as f64, 250.0))
            .collect();
        let area = PaperSize::A0.paper();
        let a = arrange(&items, area);
        assert!(a.fits(area));
        assert_eq!(a.placements.len(), 7);
        for (i, p) in a.placements.iter().enumerate() {
            assert!(RectMm::new(0.0, 0.0, area.width, area.height).contains(&p.rect));
            for q in &a.placements[i + 1..] {
                let grown = RectMm::new(
                    p.rect.x - GAP + 1e-6,
                    p.rect.y - GAP + 1e-6,
                    p.rect.w + 2.0 * GAP - 2e-6,
                    p.rect.h + 2.0 * GAP - 2e-6,
                );
                assert!(!grown.overlaps(&q.rect), "{p:?} too close to {q:?}");
            }
        }
    }

    #[test]
    fn the_smallest_fitting_paper_is_found() {
        // 30 × 40 cells = 762 × 1016 mm: too large for A1, fits A0.
        let items = [item(762.0, 1016.0)];
        let papers: Vec<Paper> = [PaperSize::A2, PaperSize::A0, PaperSize::A1]
            .iter()
            .map(|p| p.paper())
            .collect();
        let (p, a) = smallest_fitting(&items, &papers, Orientation::Auto).unwrap();
        assert_eq!(p, PaperSize::A0.paper());
        assert!(a.fits(p));
        assert!(smallest_fitting(&[item(2000.0, 2000.0)], &papers, Orientation::Auto).is_none());
    }

    #[test]
    fn a_fixed_orientation_is_kept() {
        let items = [item(1000.0, 600.0)];
        let papers = [PaperSize::A0.paper()];
        let (p, _) = smallest_fitting(&items, &papers, Orientation::Landscape).unwrap();
        assert!(p.is_landscape());
    }
}
