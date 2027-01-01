//! Use case: paths (Path tool, Select tool) and their geometry for the
//! renderer and the bake: the smoothed centerline, a strip of triangles
//! around it, and where a point lies relative to it.

use mapsloth_domain::{
    command::{AddPathCommand, CommandError, RemovePathCommand, SetPathCommand},
    geometry::Point,
    id::{LayerId, PathId},
    opaque::Opaque,
    path::Path,
    scene::{ContentHash, Layer, Scene},
    wall::closest_on_segment,
};

use crate::{editor::SceneEditor, layers, ports::IdGenerator};

/// Curve points per segment of a smooth path: at least this many…
const MIN_STEPS: usize = 4;
/// …at most this many…
const MAX_STEPS: usize = 96;
/// …so that steps are at most this long (grid units)…
const STEP_LENGTH: f64 = 0.2;
/// …and turn at most this much each (radians, about 5°).
const STEP_TURN: f64 = 0.09;

/// The line the path follows: a Catmull–Rom curve through the points if
/// smooth, else the points; closed paths end where they start.
pub fn centerline(path: &Path) -> Vec<Point> {
    let pts = &path.points;
    let n = pts.len();
    if n < 2 {
        return pts.clone();
    }
    let segments = if path.closed { n } else { n - 1 };
    if !path.smooth {
        let mut out = pts.clone();
        if path.closed {
            out.push(pts[0]);
        }
        return out;
    }
    let at = |i: isize| -> Point {
        if path.closed {
            pts[i.rem_euclid(n as isize) as usize]
        } else {
            pts[i.clamp(0, n as isize - 1) as usize]
        }
    };
    let mut out = Vec::new();
    for s in 0..segments as isize {
        let (p0, p1, p2, p3) = (at(s - 1), at(s), at(s + 1), at(s + 2));
        let steps = steps(p0, p1, p2, p3);
        for k in 0..steps {
            let t = k as f64 / steps as f64;
            let (t2, t3) = (t * t, t * t * t);
            let c = |a: f64, b: f64, c: f64, d: f64| {
                0.5 * (2.0 * b
                    + (-a + c) * t
                    + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2
                    + (-a + 3.0 * b - 3.0 * c + d) * t3)
            };
            out.push(Point::new(
                c(p0.x, p1.x, p2.x, p3.x),
                c(p0.y, p1.y, p2.y, p3.y),
            ));
        }
    }
    out.push(at(segments as isize));
    out
}

/// How many steps the curve from `p1` to `p2` gets: enough that each is
/// short and turns little (long segments and tight bends get more).
fn steps(p0: Point, p1: Point, p2: Point, p3: Point) -> usize {
    // The curve's tangents at its ends (Catmull–Rom), and how far it turns.
    let t1 = Point::new(p2.x - p0.x, p2.y - p0.y);
    let t2 = Point::new(p3.x - p1.x, p3.y - p1.y);
    let turn = (t1.x * t2.y - t1.y * t2.x)
        .atan2(t1.x * t2.x + t1.y * t2.y)
        .abs();
    // The curve is no longer than its control polygon's middle third and tangents.
    let length = p1.distance(p2) + (t1.x.hypot(t1.y) + t2.x.hypot(t2.y)) / 6.0;
    let by_length = (length / STEP_LENGTH).ceil();
    let by_turn = (turn / STEP_TURN).ceil();
    (by_length.max(by_turn) as usize).clamp(MIN_STEPS, MAX_STEPS)
}

/// One vertex of a path strip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StripVertex {
    /// Position in grid units.
    pub position: Point,
    /// Distance along the centerline, in grid units.
    pub along: f64,
    /// Across the path: 0 = left edge, 1 = right edge.
    pub across: f64,
}

/// Triangles (three vertices each) covering the path, with mitered joins.
pub fn strip(path: &Path) -> Vec<StripVertex> {
    let line = centerline(path);
    if line.len() < 2 {
        return Vec::new();
    }
    let half = path.width / 2.0;
    let normal = |a: Point, b: Point| {
        let l = a.distance(b).max(1e-12);
        Point::new(-(b.y - a.y) / l, (b.x - a.x) / l)
    };
    let n = line.len();
    let mut along = 0.0;
    let mut sides = Vec::with_capacity(n);
    for i in 0..n {
        if i > 0 {
            along += line[i - 1].distance(line[i]);
        }
        // A loop's first and last points are the same: joined there too.
        let seam = path.closed && n > 2;
        let before = if i > 0 {
            Some(normal(line[i - 1], line[i]))
        } else {
            seam.then(|| normal(line[n - 2], line[0]))
        };
        let after = if i + 1 < n {
            Some(normal(line[i], line[i + 1]))
        } else {
            seam.then(|| normal(line[n - 1], line[1]))
        };
        let m = match (before, after) {
            (Some(a), Some(b)) => {
                let sum = Point::new(a.x + b.x, a.y + b.y);
                let l = sum.x.hypot(sum.y).max(1e-12);
                let m = Point::new(sum.x / l, sum.y / l);
                // Miter length, limited so sharp turns don't spike.
                let scale = 1.0 / (m.x * a.x + m.y * a.y).max(0.5);
                Point::new(m.x * scale, m.y * scale)
            }
            (Some(a), None) | (None, Some(a)) => a,
            (None, None) => Point::new(0.0, 1.0),
        };
        let p = line[i];
        sides.push((
            StripVertex {
                position: Point::new(p.x + m.x * half, p.y + m.y * half),
                along,
                across: 0.0,
            },
            StripVertex {
                position: Point::new(p.x - m.x * half, p.y - m.y * half),
                along,
                across: 1.0,
            },
        ));
    }
    unfold(&mut sides, &line, |s| &mut s.0);
    unfold(&mut sides, &line, |s| &mut s.1);
    let mut out = Vec::with_capacity((n - 1) * 6);
    for w in sides.windows(2) {
        let ((l0, r0), (l1, r1)) = (w[0], w[1]);
        out.extend([l0, r0, l1, l1, r0, r1]);
    }
    out
}

/// Keeps one edge of a strip from folding back over itself on the inside
/// of a bend tighter than half the width: a vertex that would lie behind
/// the one before it (against the direction of the line's step between
/// them) stays where that one is, so the inner edge pivots on a point and
/// the texture is drawn once there instead of crumpled twice. (Measured
/// against that step, not the chord around the point: at a sharp corner
/// the chord points back and whole sides would collapse.)
fn unfold(
    sides: &mut [(StripVertex, StripVertex)],
    line: &[Point],
    edge: impl Fn(&mut (StripVertex, StripVertex)) -> &mut StripVertex,
) {
    let mut last: Option<Point> = None;
    for (i, side) in sides.iter_mut().enumerate() {
        let v = edge(side);
        let (a, b) = (line[i.saturating_sub(1)], line[i]);
        let dir = Point::new(b.x - a.x, b.y - a.y);
        if let Some(prev) = last {
            let step = Point::new(v.position.x - prev.x, v.position.y - prev.y);
            if step.x * dir.x + step.y * dir.y < 0.0 {
                v.position = prev;
                continue;
            }
        }
        last = Some(v.position);
    }
}

/// Where `p` lies relative to a centerline: the distance to it, the
/// distance along it, and the side (positive = left, like `across` 0).
pub fn locate(line: &[Point], p: Point) -> Option<(f64, f64, f64)> {
    let mut best: Option<(f64, f64, f64)> = None;
    let mut along = 0.0;
    for w in line.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (q, d) = closest_on_segment(p, a, b);
        if best.is_none_or(|(bd, ..)| d < bd) {
            let cross = (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
            best = Some((d, along + a.distance(q), cross.signum()));
        }
        along += a.distance(b);
    }
    best
}

/// Places along the line through `points`, at most `spacing` apart,
/// starting at the first; `None` if that would be more than `most`.
pub fn steps_along(points: &[Point], spacing: f64, most: usize) -> Option<Vec<Point>> {
    let mut steps = Vec::with_capacity(points.len());
    let mut total = 1.0;
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let n = ((b.x - a.x).hypot(b.y - a.y) / spacing).ceil().max(1.0);
        total += n;
        // `max` turned NaN into 1; an infinite length is caught here.
        if total > most as f64 {
            return None;
        }
        steps.push(n as usize);
    }
    let mut out: Vec<Point> = points.first().copied().into_iter().collect();
    for (pair, steps) in points.windows(2).zip(steps) {
        let (a, b) = (pair[0], pair[1]);
        out.extend((1..=steps).map(|i| {
            let t = i as f64 / steps as f64;
            Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
        }));
    }
    Some(out)
}

/// How far (grid units) the control points of a freehand stroke may let
/// the path stray from where the pointer went.
pub const STROKE_TOLERANCE: f64 = 0.15;

/// The few points of a freehand stroke that keep its shape (within
/// `tolerance`): Ramer–Douglas–Peucker. The first and last point stay.
pub fn simplify(points: &[Point], tolerance: f64) -> Vec<Point> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;
    let mut spans = vec![(0, points.len() - 1)];
    while let Some((a, b)) = spans.pop() {
        let farthest = (a + 1..b)
            .map(|i| (i, closest_on_segment(points[i], points[a], points[b]).1))
            .max_by(|x, y| x.1.total_cmp(&y.1));
        if let Some((i, d)) = farthest
            && d > tolerance
        {
            keep[i] = true;
            spans.extend([(a, i), (i, b)]);
        }
    }
    points
        .iter()
        .zip(keep)
        .filter_map(|(p, k)| k.then_some(*p))
        .collect()
}

/// Adds a path through `points` on `layer` (`None`: the ground; one undo
/// step).
pub fn add_path(
    editor: &mut SceneEditor,
    ids: &mut dyn IdGenerator,
    points: Vec<Point>,
    width: f64,
    texture: ContentHash,
    layer: Option<LayerId>,
) -> Result<PathId, CommandError> {
    let id = PathId(ids.next_id());
    let path = Path {
        id,
        layer,
        points,
        width,
        texture,
        closed: false,
        smooth: true,
        fade: 0.3,
        opaque: Opaque::default(),
    };
    editor.execute(&AddPathCommand { path, at: None })?;
    Ok(id)
}

/// The topmost path covering `p` (or within `reach` of its edge) that can
/// be edited: not on a hidden or locked layer.
pub fn path_at(scene: &Scene, p: Point, reach: f64) -> Option<PathId> {
    // Bottom to top: the leading Floor layers, the ground, the other layers.
    let ground = layers::draw_plan(scene).ground;
    let (below, above) = scene.layers.split_at(ground);
    let on = |l: &[Layer]| l.iter().map(|l| Some(l.id)).collect::<Vec<_>>();
    let order: Vec<Option<LayerId>> = [on(below), vec![None], on(above)].concat();
    order
        .into_iter()
        .rev()
        .filter(|layer| scene.is_editable(*layer))
        .flat_map(|layer| {
            let mut paths: Vec<_> = scene.paths_on(layer).collect();
            paths.reverse();
            paths
        })
        .find(|path| {
            locate(&centerline(path), p).is_some_and(|(d, ..)| d <= path.width / 2.0 + reach)
        })
        .map(|path| path.id)
}

/// Index of path `id`'s control point nearest to `p`, within `reach`.
pub fn point_at(scene: &Scene, id: PathId, p: Point, reach: f64) -> Option<usize> {
    scene
        .path(id)?
        .points
        .iter()
        .enumerate()
        .map(|(i, q)| (i, q.distance(p)))
        .filter(|(_, d)| *d <= reach)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// Changes path `id` with `change` (one step; within a transaction part of it).
pub fn edit_path(
    editor: &mut SceneEditor,
    id: PathId,
    change: impl FnOnce(&mut Path),
) -> Result<(), CommandError> {
    let mut path = editor
        .scene()
        .path(id)
        .cloned()
        .ok_or(CommandError::UnknownPath(id))?;
    change(&mut path);
    editor.execute(&SetPathCommand { path })
}

/// Removes path `id` (one undo step).
pub fn remove_path(editor: &mut SceneEditor, id: PathId) -> Result<(), CommandError> {
    editor.execute(&RemovePathCommand { id })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        document::{Document, new_scene},
        ports::SequentialIdGenerator,
    };

    fn texture() -> ContentHash {
        ContentHash::parse(&format!("sha256-{}", "8".repeat(64))).unwrap()
    }

    fn road(points: Vec<Point>, smooth: bool) -> Path {
        Path {
            id: PathId(1),
            layer: None,
            points,
            width: 2.0,
            texture: texture(),
            closed: false,
            smooth,
            fade: 0.3,
            opaque: Opaque::default(),
        }
    }

    #[test]
    fn smooth_lines_pass_through_the_points() {
        let pts = vec![
            Point::new(0.0, 0.0),
            Point::new(4.0, 2.0),
            Point::new(8.0, 0.0),
        ];
        let line = centerline(&road(pts.clone(), true));
        let steps = line.windows(2).map(|w| w[0].distance(w[1]));
        assert!(
            steps.clone().all(|d| d <= STEP_LENGTH + 1e-9),
            "short steps"
        );
        for p in &pts {
            assert!(line.iter().any(|q| p.distance(*q) < 1e-9), "{p:?}");
        }
        assert_eq!(centerline(&road(pts.clone(), false)), pts);
    }

    #[test]
    fn a_tight_bend_turns_in_small_steps_and_its_inner_edge_never_folds_back() {
        // A hairpin narrower than the path is wide.
        let path = Path {
            width: 2.0,
            ..road(
                vec![
                    Point::new(0.0, 0.0),
                    Point::new(6.0, 0.0),
                    Point::new(6.0, 1.0),
                    Point::new(0.0, 1.0),
                ],
                true,
            )
        };
        let line = centerline(&path);
        for w in line.windows(3) {
            let (a, b) = (
                Point::new(w[1].x - w[0].x, w[1].y - w[0].y),
                Point::new(w[2].x - w[1].x, w[2].y - w[1].y),
            );
            let turn = (a.x * b.y - a.y * b.x).atan2(a.x * b.x + a.y * b.y).abs();
            assert!(turn < 0.2, "turns {turn} rad in one step");
        }
        // Along each edge, no vertex lies behind the one before it.
        let s = strip(&path);
        let quads: Vec<&[StripVertex]> = s.chunks(6).collect();
        for (i, q) in quads.iter().enumerate() {
            let (l0, r0, l1, r1) = (q[0], q[1], q[2], q[5]);
            let mid = |a: Point, b: Point| Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
            let (c0, c1) = (mid(l0.position, r0.position), mid(l1.position, r1.position));
            let dir = Point::new(c1.x - c0.x, c1.y - c0.y);
            for (a, b) in [(l0, l1), (r0, r1)] {
                let step = Point::new(b.position.x - a.position.x, b.position.y - a.position.y);
                assert!(
                    step.x * dir.x + step.y * dir.y >= -1e-9,
                    "quad {i}: an edge runs backwards"
                );
            }
        }
    }

    #[test]
    fn a_sharp_corner_before_a_longer_side_keeps_both_sides_drawn() {
        // A thin wall's triangle (in cells) with corners of about 40°: every
        // side is covered, none collapses to a line.
        let corners = [
            Point::new(28.0, 8.0),
            Point::new(25.1, 4.0),
            Point::new(33.0, 5.3),
            Point::new(28.0, 8.0),
        ];
        for start in 0..3 {
            let points: Vec<Point> = (0..4).map(|k| corners[(start + k) % 3]).collect();
            let path = Path {
                width: 0.3,
                ..road(points.clone(), false)
            };
            let s = strip(&path);
            assert_eq!(s.len(), 18, "three quads");
            for (i, q) in s.chunks(6).enumerate() {
                let area = |a: Point, b: Point, c: Point| {
                    ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).abs() / 2.0
                };
                let covered = area(q[0].position, q[1].position, q[2].position)
                    + area(q[3].position, q[4].position, q[5].position);
                let side = points[i].distance(points[i + 1]);
                assert!(
                    covered > 0.5 * side * path.width,
                    "start {start}, side {i}: covers {covered}, should be about {}",
                    side * path.width
                );
            }
        }
    }

    #[test]
    fn a_stroke_keeps_few_points_and_its_shape() {
        // A wobbly line along x, then a corner up.
        let mut stroke: Vec<Point> = (0..=50)
            .map(|i| Point::new(i as f64 * 0.1, (i as f64).sin() * 0.03))
            .collect();
        stroke.extend((1..=30).map(|i| Point::new(5.0, i as f64 * -0.1)));
        let kept = simplify(&stroke, STROKE_TOLERANCE);
        assert_eq!(kept.first(), stroke.first());
        assert_eq!(kept.last(), stroke.last());
        assert!(kept.len() <= 4, "{kept:?}");
        assert!(
            kept.iter().any(|p| p.distance(Point::new(5.0, 0.0)) < 0.2),
            "the corner stays"
        );
    }

    #[test]
    fn the_strip_is_as_wide_as_the_path() {
        let path = road(vec![Point::new(0.0, 0.0), Point::new(10.0, 0.0)], false);
        let s = strip(&path);
        assert_eq!(s.len(), 6);
        let ys: Vec<f64> = s.iter().map(|v| v.position.y).collect();
        assert!(ys.iter().all(|y| (y.abs() - 1.0).abs() < 1e-9));
        assert_eq!(s.iter().map(|v| v.along).fold(0.0, f64::max), 10.0);
    }

    #[test]
    fn a_loop_is_joined_where_it_starts() {
        let mut square = road(
            vec![
                Point::new(0.0, 0.0),
                Point::new(4.0, 0.0),
                Point::new(4.0, 4.0),
                Point::new(0.0, 4.0),
            ],
            false,
        );
        square.closed = true;
        let s = strip(&square);
        let at = |along: f64| -> Vec<Point> {
            let mut p: Vec<Point> = s
                .iter()
                .filter(|v| (v.along - along).abs() < 1e-9)
                .map(|v| v.position)
                .collect();
            p.sort_by(|a, b| a.x.total_cmp(&b.x));
            p.dedup();
            p
        };
        // Start and end are the same mitred corner: the edges meet
        // diagonally at (0, 0) (no notch at the seam).
        let corner = vec![Point::new(-1.0, -1.0), Point::new(1.0, 1.0)];
        assert_eq!(at(0.0), corner);
        assert_eq!(at(16.0), corner);
    }

    #[test]
    fn locate_measures_distance_along_and_side() {
        let line = [Point::new(0.0, 0.0), Point::new(10.0, 0.0)];
        let (d, along, side) = locate(&line, Point::new(3.0, 0.5)).unwrap();
        assert!((d - 0.5).abs() < 1e-9 && (along - 3.0).abs() < 1e-9);
        let (.., other) = locate(&line, Point::new(3.0, -0.5)).unwrap();
        assert_ne!(side, other);
    }

    #[test]
    fn paths_are_added_found_edited_and_removed() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let pts = vec![Point::new(2.0, 2.0), Point::new(10.0, 2.0)];
        let id = add_path(doc.editor_mut(), &mut ids, pts, 2.0, texture(), None).unwrap();
        assert_eq!(path_at(doc.scene(), Point::new(6.0, 2.9), 0.0), Some(id));
        assert_eq!(path_at(doc.scene(), Point::new(6.0, 4.0), 0.0), None);
        assert_eq!(
            point_at(doc.scene(), id, Point::new(9.8, 2.1), 0.5),
            Some(1)
        );
        edit_path(doc.editor_mut(), id, |p| {
            p.points[1] = Point::new(10.0, 6.0)
        })
        .unwrap();
        assert_eq!(
            doc.scene().path(id).unwrap().points[1],
            Point::new(10.0, 6.0)
        );
        remove_path(doc.editor_mut(), id).unwrap();
        assert!(doc.scene().paths.is_empty());
    }
}
