//! How wall art ends at a breach (ADR-0070): the strip cut back and
//! crumbled to an irregular edge, with chunks of the wall lying in the
//! opening. All seeded, so a breach looks the same every time.

use std::f64::consts::TAU;

use mapsloth_domain::geometry::Point;

use crate::{paths::StripVertex, scatter::Rng};

/// How far a ragged end is cut back, as a share of the wall's thickness;
/// the crumbled edge reaches from there up to about as far again.
pub const CUT_BACK: f64 = 0.8;
/// Samples across the crumbled edge.
const SAMPLES: usize = 32;
/// Octaves of the edge's noise: coarse bites, then finer chips.
const OCTAVES: u32 = 4;

/// A wall art strip's end at a breach.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ragged {
    /// The seed of its edge and rubble.
    pub seed: u64,
    /// How long the breach is (grid units): its rubble spreads over the
    /// half of it next to this end.
    pub gap: f64,
}

/// A ragged end of a strip of wall art.
#[derive(Debug, Clone, Copy)]
pub struct End {
    /// The left corner (`across` 0) of the strip's cut back end edge.
    pub left: Point,
    /// Its right corner (`across` 1).
    pub right: Point,
    /// The direction out of the strip, unit length.
    pub out: Point,
    /// `along` at the end edge.
    pub along: f64,
    /// How `along` changes going out: +1 or -1.
    pub sense: f64,
    /// The wall's thickness.
    pub width: f64,
}

/// Value noise in 0..=1 at `t` (0..=1) from `values` (evenly spaced, the
/// first at 0 and the last at 1), smoothly interpolated.
fn smooth(values: &[f64], t: f64) -> f64 {
    let n = values.len() - 1;
    let x = t.clamp(0.0, 1.0) * n as f64;
    let i = (x.floor() as usize).min(n - 1);
    let f = x - i as f64;
    let s = f * f * (3.0 - 2.0 * f);
    values[i] + (values[i + 1] - values[i]) * s
}

/// Triangles of a crumbled end and the rubble in front of it.
pub fn ragged_end(end: &End, ragged: Ragged) -> Vec<StripVertex> {
    let mut rng = Rng::new(ragged.seed ^ 0x5bd1_e995_7f4a_7c15);
    let w = end.width;
    let side = Point::new(end.right.x - end.left.x, end.right.y - end.left.y);
    // The edge: slanted (one face broken back further than the other),
    // with bites and chips of noise on top.
    let (s0, s1) = (0.15 + 0.85 * rng.unit(), 0.15 + 0.85 * rng.unit());
    let octaves: Vec<Vec<f64>> = (0..OCTAVES)
        .map(|o| (0..=(2usize << o)).map(|_| rng.unit() - 0.5).collect())
        .collect();
    let reach = |t: f64, rng: &mut Rng| {
        let slant = s0 + (s1 - s0) * t;
        let noise: f64 = octaves
            .iter()
            .enumerate()
            .map(|(o, v)| 0.9 / f64::from(1u32 << o) * smooth(v, t))
            .sum();
        let chip = 0.08 * (rng.unit() - 0.5);
        w * (slant + noise + chip).clamp(0.04, 1.8)
    };
    let at = |t: f64, d: f64, across: f64| StripVertex {
        position: Point::new(
            end.left.x + side.x * t + end.out.x * d,
            end.left.y + side.y * t + end.out.y * d,
        ),
        along: end.along + end.sense * d,
        across,
    };
    let mut out = Vec::new();
    let tips: Vec<f64> = (0..=SAMPLES)
        .map(|k| reach(k as f64 / SAMPLES as f64, &mut rng))
        .collect();
    for k in 0..SAMPLES {
        let (t0, t1) = (k as f64 / SAMPLES as f64, (k + 1) as f64 / SAMPLES as f64);
        let (b0, b1) = (at(t0, 0.0, t0), at(t1, 0.0, t1));
        let (o0, o1) = (at(t0, tips[k], t0), at(t1, tips[k + 1], t1));
        out.extend([b0, b1, o1, b0, o1, o0]);
    }
    let edge = tips.iter().sum::<f64>() / tips.len() as f64;
    out.extend(rubble(end, edge, ragged.gap, &mut rng));
    out
}

/// Chunks of the wall broken off and lying in front of its end (`edge`:
/// how far the crumbled edge reaches on average) over its half of the
/// breach (`gap` long), heaped at the foot of the wall; each shows a piece
/// of the wall's texture, turned.
fn rubble(end: &End, edge: f64, gap: f64, rng: &mut Rng) -> Vec<StripVertex> {
    let w = end.width;
    let middle = Point::new(
        (end.left.x + end.right.x) / 2.0,
        (end.left.y + end.right.y) / 2.0,
    );
    // Across the wall, unit length, from its left face to its right.
    let across = Point::new(-end.out.y, end.out.x);
    let towards_right = {
        let r = Point::new(end.right.x - middle.x, end.right.y - middle.y);
        if r.x * across.x + r.y * across.y >= 0.0 {
            1.0
        } else {
            -1.0
        }
    };
    // From the foot of the edge to the middle of the breach.
    let (near, far) = (edge * 0.6, (gap / 2.0 + CUT_BACK * w + 0.2 * w).max(edge));
    let count = (5.0 + 3.0 * (far - near) / w * (0.7 + 0.6 * rng.unit())).min(40.0) as usize;
    let mut out = Vec::new();
    for _ in 0..count {
        // A heap: chunks of all sizes, most at the foot of the wall and
        // within its band, fewer further out and to the sides.
        let size = w * (0.1 + 0.3 * rng.unit().powf(1.5));
        let reach = rng.unit().powf(1.6);
        let distance = near + (far - near) * reach;
        let lateral = w * (0.35 + 0.5 * reach) * (rng.unit() * 2.0 - 1.0);
        let centre = Point::new(
            middle.x + end.out.x * distance + across.x * lateral,
            middle.y + end.out.y * distance + across.y * lateral,
        );
        let turn = rng.unit() * TAU;
        let (sin, cos) = turn.sin_cos();
        // Where on the wall the chunk came from (texture coordinates).
        let from_along = end.along - end.sense * w * (0.2 + rng.unit());
        let from_across = 0.25 + 0.5 * rng.unit();
        let corners = 5 + (rng.unit() * 3.0) as usize;
        let start = rng.unit() * TAU;
        let ring: Vec<(f64, f64)> = (0..corners)
            .map(|k| {
                let a = start + TAU * (k as f64 + 0.35 * rng.unit()) / corners as f64;
                let r = size * (0.55 + 0.45 * rng.unit());
                (a.cos() * r, a.sin() * r)
            })
            .collect();
        let vertex = |(x, y): (f64, f64)| {
            // Turned on the map; the texture as it was on the wall.
            let (tx, ty) = (x * cos - y * sin, x * sin + y * cos);
            StripVertex {
                position: Point::new(
                    centre.x + end.out.x * tx + across.x * ty,
                    centre.y + end.out.y * tx + across.y * ty,
                ),
                along: from_along + end.sense * x,
                across: (from_across + towards_right * y / w).clamp(0.0, 1.0),
            }
        };
        let hub = vertex((0.0, 0.0));
        for k in 0..corners {
            out.extend([hub, vertex(ring[k]), vertex(ring[(k + 1) % corners])]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn end() -> End {
        End {
            left: Point::new(4.0, -0.5),
            right: Point::new(4.0, 0.5),
            out: Point::new(1.0, 0.0),
            along: 4.0,
            sense: 1.0,
            width: 1.0,
        }
    }

    fn ragged(seed: u64) -> Ragged {
        Ragged { seed, gap: 3.0 }
    }

    #[test]
    fn a_ragged_end_is_irregular_and_has_rubble_in_front() {
        let a = ragged_end(&end(), ragged(3));
        assert_eq!(a, ragged_end(&end(), ragged(3)), "the same each time");
        assert_ne!(
            a,
            ragged_end(&end(), ragged(4)),
            "another seed, another edge"
        );
        let edge = &a[..SAMPLES * 6];
        let tips: Vec<f64> = edge.chunks(6).map(|t| t[5].position.x - 4.0).collect();
        let (lo, hi) = tips
            .iter()
            .fold((f64::MAX, f64::MIN), |(l, h), &d| (l.min(d), h.max(d)));
        assert!(hi - lo > 0.3, "uneven: {lo}..{hi}");
        assert!(tips.iter().all(|d| (0.0..=1.8).contains(d)));
        // Rubble: beyond the end edge, within reach of it.
        let rubble = &a[SAMPLES * 6..];
        assert!(rubble.len() >= 8 * 15);
        // Over this end's half of the breach (1.5 + cut back), not past it.
        assert!(
            rubble
                .iter()
                .all(|v| v.position.x > 3.5 && v.position.x < 4.0 + 3.0)
        );
        let wider = Ragged { seed: 3, gap: 8.0 };
        assert!(
            ragged_end(&end(), wider).len() > a.len(),
            "more rubble in a longer breach"
        );
        assert!(rubble.iter().all(|v| (0.0..=1.0).contains(&v.across)));
    }
}
