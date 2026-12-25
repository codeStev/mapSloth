//! Levels arranged on a poster by hand (ADR-0126): starts from the
//! automatic layout, then levels are moved and turned one at a time. The
//! poster keeps its size and scale meanwhile.

use super::arrange::GAP;
use super::layout::{Placed, PrintLayout, PrintLevel};
use super::paper::{Mm, Paper, RectMm};
use super::sheets::{Axis, mirrored};

/// How near (as a part of the poster's longer side, but at least
/// [`LEAST_REACH`]) an edge must come to a line to be drawn onto it.
const REACH: f64 = 0.01;
const LEAST_REACH: Mm = 3.0;
/// Rounding.
const EPS: Mm = 1e-6;

/// Where a level lies on its side of the poster.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    /// The level's key (see [`PrintLevel`]).
    pub level: usize,
    /// Its name.
    pub name: String,
    /// On the back (coordinates seen from behind).
    pub back: bool,
    /// Where its map lies.
    pub rect: RectMm,
    /// Turned by 90° clockwise.
    pub turned: bool,
}

/// A poster arranged by hand.
#[derive(Debug, Clone, PartialEq)]
pub struct ByHand {
    /// The poster's size, as turned.
    pub result: Paper,
    /// Its name.
    pub result_name: String,
    /// How large one cell is printed.
    pub cell: Mm,
    /// Every level on it.
    pub places: Vec<Place>,
    /// Where sheets meet, across and down, on the front and (seen from
    /// behind) on the back.
    seams: [[Vec<Mm>; 2]; 2],
}

/// Why a level stays where it is.
#[derive(Debug, Clone, PartialEq)]
pub enum MoveError {
    /// It would lie on this level.
    Overlaps(String),
    /// Turned, it is larger than the poster.
    TooLarge,
}

impl std::fmt::Display for MoveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MoveError::Overlaps(name) => write!(f, "it would lie on {name}"),
            MoveError::TooLarge => write!(f, "turned, it is larger than the poster"),
        }
    }
}

impl std::error::Error for MoveError {}

fn seams(axis: &Axis, back: bool) -> Vec<Mm> {
    (1..axis.count)
        .map(|i| {
            if back {
                axis.visible_back(i).0
            } else {
                axis.visible_front(i).0
            }
        })
        .collect()
}

impl ByHand {
    /// `layout` as it is, to be changed by hand.
    pub fn of(layout: &PrintLayout) -> Self {
        let places = |placed: &[Placed], back: bool| -> Vec<Place> {
            placed
                .iter()
                .map(|p| Place {
                    level: p.level.key,
                    name: p.level.name.clone(),
                    back,
                    rect: p.map,
                    turned: p.turned,
                })
                .collect()
        };
        let (cols, rows) = (&layout.grid.cols, &layout.grid.rows);
        let width = layout.result.width;
        Self {
            result: layout.result,
            result_name: layout.result_name.clone(),
            cell: layout.cell(),
            places: [places(&layout.front, false), places(&layout.back, true)].concat(),
            seams: [
                [seams(cols, false), seams(rows, false)],
                [
                    seams(cols, true).into_iter().map(|x| width - x).collect(),
                    seams(rows, true),
                ],
            ],
        }
    }

    /// Whether `level` is on this poster.
    pub fn has(&self, level: usize) -> bool {
        self.places.iter().any(|p| p.level == level)
    }

    /// `level` moved so its top left corner lies at `x`, `y`: kept on the
    /// poster, and drawn onto a sheet's edge or in line with (or a gap
    /// away from) another level when it comes near.
    pub fn moved(&self, level: usize, x: Mm, y: Mm) -> Result<Self, MoveError> {
        self.changed(level, |p| {
            let r = p.rect;
            let others: Vec<RectMm> = self.others(level, p.back).map(|o| o.rect).collect();
            let [across, down] = &self.seams[usize::from(p.back)];
            let reach = (self.result.width.max(self.result.height) * REACH).max(LEAST_REACH);
            let spans = |get: fn(&RectMm) -> (Mm, Mm)| others.iter().map(get).collect::<Vec<_>>();
            Place {
                rect: RectMm::new(
                    snapped(x, r.w, across, &spans(|o| (o.x, o.right())), reach),
                    snapped(y, r.h, down, &spans(|o| (o.y, o.bottom())), reach),
                    r.w,
                    r.h,
                ),
                ..p.clone()
            }
        })
    }

    /// `level` turned by 90° about its middle, kept on the poster.
    pub fn turned(&self, level: usize) -> Result<Self, MoveError> {
        self.changed(level, |p| {
            let r = p.rect;
            Place {
                rect: RectMm::new(r.x + (r.w - r.h) / 2.0, r.y + (r.h - r.w) / 2.0, r.h, r.w),
                turned: !p.turned,
                ..p.clone()
            }
        })
    }

    fn others(&self, level: usize, back: bool) -> impl Iterator<Item = &Place> {
        self.places
            .iter()
            .filter(move |o| o.level != level && o.back == back)
    }

    /// This with `level`'s place changed by `change`, if it is allowed there.
    fn changed(&self, level: usize, change: impl Fn(&Place) -> Place) -> Result<Self, MoveError> {
        let mut new = self.clone();
        for p in &mut new.places {
            if p.level != level {
                continue;
            }
            let mut place = change(p);
            let r = &mut place.rect;
            let (w, h) = (self.result.width - r.w, self.result.height - r.h);
            if w < -EPS || h < -EPS {
                return Err(MoveError::TooLarge);
            }
            r.x = r.x.clamp(0.0, w.max(0.0));
            r.y = r.y.clamp(0.0, h.max(0.0));
            let inner = RectMm::new(r.x + EPS, r.y + EPS, r.w - 2.0 * EPS, r.h - 2.0 * EPS);
            if let Some(o) = self.others(level, p.back).find(|o| o.rect.overlaps(&inner)) {
                return Err(MoveError::Overlaps(o.name.clone()));
            }
            *p = place;
        }
        Ok(new)
    }

    /// `levels` where they were put on the front or `back`; none if one
    /// has no place or another size by now.
    pub(super) fn placed(&self, levels: &[PrintLevel], back: bool) -> Option<Vec<Placed>> {
        levels
            .iter()
            .map(|l| {
                let p = self
                    .places
                    .iter()
                    .find(|p| p.level == l.key && p.back == back)?;
                let (w, h) = (l.width * self.cell, l.height * self.cell);
                let (w, h) = if p.turned { (h, w) } else { (w, h) };
                let same = (p.rect.w - w).abs() < 0.01 && (p.rect.h - h).abs() < 0.01;
                same.then(|| Placed {
                    level: PrintLevel {
                        cell: self.cell,
                        ..l.clone()
                    },
                    map: p.rect,
                    turned: p.turned,
                    name: None,
                })
            })
            .collect()
    }

    /// Where levels lie on the front or `back`, in front coordinates.
    pub(super) fn covers(placed: &[Placed], back: bool, width: Mm) -> Vec<RectMm> {
        placed
            .iter()
            .map(|p| if back { mirrored(p.map, width) } else { p.map })
            .collect()
    }
}

/// `at` (a level `len` long) drawn onto the nearest line within `reach`:
/// a seam (either edge), another level's edges, or a gap beside them.
fn snapped(at: Mm, len: Mm, seams: &[Mm], others: &[(Mm, Mm)], reach: Mm) -> Mm {
    let seams = seams.iter().flat_map(|s| [*s, s - len]);
    let others = others
        .iter()
        .flat_map(|(start, end)| [*start, end - len, end + GAP, start - GAP - len]);
    seams
        .chain(others)
        .filter(|line| (line - at).abs() <= reach)
        .min_by(|a, b| (a - at).abs().total_cmp(&(b - at).abs()))
        .unwrap_or(at)
}

#[cfg(test)]
mod tests {
    use super::super::layout::{Grouping, PrintJob, PrintSettings, ResultSize, Scale, plan};
    use super::super::paper::{MM_PER_CELL, Orientation, PaperSize};
    use super::*;

    fn level(key: usize, w: f64, h: f64) -> PrintLevel {
        PrintLevel {
            key,
            name: format!("Level {key}"),
            width: w,
            height: h,
            cell: MM_PER_CELL,
        }
    }

    /// 10 mm a cell on an A1 poster (841 × 594).
    fn settings() -> PrintSettings {
        PrintSettings {
            result: ResultSize::Paper(PaperSize::A1, Orientation::Landscape),
            scale: Scale::Cell(10.0),
            ..PrintSettings::default()
        }
    }

    fn job(back: &[PrintLevel]) -> PrintJob {
        PrintJob {
            front: vec![level(0, 20.0, 10.0), level(1, 10.0, 10.0)],
            back: back.to_vec(),
            grouping: Grouping::Together,
            ..PrintJob::default()
        }
    }

    fn rect(h: &ByHand, level: usize) -> RectMm {
        h.places.iter().find(|p| p.level == level).unwrap().rect
    }

    #[test]
    fn levels_stay_where_they_are_put() {
        let mut job = job(&[level(2, 12.0, 8.0)]);
        let first = plan(&job, &settings()).unwrap();
        let hand = ByHand::of(&first.posters[0]);
        job.by_hand = vec![hand.clone()];
        let same = plan(&job, &settings()).unwrap();
        assert_eq!(same.posters[0].grid, first.posters[0].grid);

        let hand = hand.moved(0, 345.0, 222.0).unwrap();
        let hand = hand.moved(2, 111.0, 333.0).unwrap();
        job.by_hand = vec![hand.clone()];
        let p = &plan(&job, &settings()).unwrap().posters[0];
        assert_eq!(ByHand::of(p).places, {
            let mut places = hand.places.clone();
            places.sort_by_key(|p| p.level);
            places
        });
        // Every part of both is printed.
        for (placed, back) in [(&p.front, false), (&p.back, true)] {
            for cover in ByHand::covers(placed, back, p.result.width) {
                let shown: f64 = p
                    .grid
                    .sheets
                    .iter()
                    .map(|s| {
                        if back {
                            s.visible_back
                        } else {
                            s.visible_front
                        }
                    })
                    .map(|v| {
                        let w = v.right().min(cover.right()) - v.x.max(cover.x);
                        let h = v.bottom().min(cover.bottom()) - v.y.max(cover.y);
                        w.max(0.0) * h.max(0.0)
                    })
                    .sum();
                assert!((shown - cover.w * cover.h).abs() < 1e-3, "{shown}");
            }
        }
    }

    #[test]
    fn levels_keep_on_the_poster_and_off_each_other() {
        let p = plan(&job(&[]), &settings()).unwrap();
        let hand = ByHand::of(&p.posters[0]);
        let far = hand.moved(0, 5000.0, -70.0).unwrap();
        let r = rect(&far, 0);
        assert!((r.right() - 841.0).abs() < 1e-9 && r.y == 0.0, "{r:?}");
        let other = rect(&hand, 1);
        assert_eq!(
            hand.moved(0, other.x + 20.0, other.y + 30.0),
            Err(MoveError::Overlaps("Level 1".into()))
        );
    }

    #[test]
    fn levels_are_drawn_onto_sheet_edges_and_beside_each_other() {
        let p = plan(&job(&[]), &settings()).unwrap();
        let layout = &p.posters[0];
        let hand = ByHand::of(layout);
        let (x, y) = (layout.grid.cols.cut(1), layout.grid.rows.cut(1));
        let r = rect(&hand.moved(0, x + 4.0, y - 4.0).unwrap(), 0);
        assert!((r.x - x).abs() < 1e-9 && (r.y - y).abs() < 1e-9, "{r:?}");
        // A gap beside the other level, in line with its top.
        let hand = hand.moved(1, 500.0, 330.0).unwrap();
        let one = rect(&hand, 1);
        let r = rect(
            &hand
                .moved(0, one.x - 200.0 - GAP + 2.0, one.y + 1.0)
                .unwrap(),
            0,
        );
        assert!((r.right() + GAP - one.x).abs() < 1e-9, "{r:?}");
        assert!((r.y - one.y).abs() < 1e-9, "{r:?}");
    }

    #[test]
    fn a_turned_level_keeps_its_middle_unless_it_leaves_the_poster() {
        let p = plan(&job(&[]), &settings()).unwrap();
        let hand = ByHand::of(&p.posters[0]).moved(0, 500.0, 300.0).unwrap();
        let before = rect(&hand, 0);
        let hand = hand.turned(0).unwrap();
        let r = rect(&hand, 0);
        assert_eq!((r.w, r.h), (100.0, 200.0));
        assert!((r.x + r.w / 2.0 - (before.x + before.w / 2.0)).abs() < 1e-9);
        assert!((r.y + r.h / 2.0 - (before.y + before.h / 2.0)).abs() < 1e-9);
        assert_eq!(rect(&hand.turned(0).unwrap(), 0), before);

        // 80 cm long: only lying does it fit on the A1.
        let long = PrintJob {
            front: vec![level(0, 80.0, 10.0)],
            ..PrintJob::default()
        };
        let p = plan(&long, &settings()).unwrap();
        assert_eq!(
            ByHand::of(&p.posters[0]).turned(0),
            Err(MoveError::TooLarge)
        );
    }

    #[test]
    fn a_level_of_another_size_by_now_is_arranged_anew() {
        let mut job = job(&[]);
        let first = plan(&job, &settings()).unwrap();
        job.by_hand = vec![
            ByHand::of(&first.posters[0])
                .moved(0, 300.0, 300.0)
                .unwrap(),
        ];
        job.front[0].width = 25.0;
        let p = &plan(&job, &settings()).unwrap().posters[0];
        assert!(p.front.iter().all(|p| p.map.x < 299.0 || p.map.y < 299.0));
    }
}
