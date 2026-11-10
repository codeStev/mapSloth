//! Use case: paths (Path tool, Select tool) and their geometry for the
//! renderer and the bake: the smoothed centerline, a strip of triangles
//! around it, and where a point lies relative to it.

use mapsloth_domain::{
    command::{AddPathCommand, CommandError, RemovePathCommand, SetPathCommand},
    geometry::Point,
    id::PathId,
    opaque::Opaque,
    path::Path,
    scene::{ContentHash, Scene},
    wall::closest_on_segment,
};

use crate::{editor::SceneEditor, ports::IdGenerator};

/// Curve points per segment of a smooth path.
const SUBDIVISIONS: usize = 8;

fn distance(a: Point, b: Point) -> f64 {
    (b.x - a.x).hypot(b.y - a.y)
}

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
    let mut out = Vec::with_capacity(segments * SUBDIVISIONS + 1);
    for s in 0..segments as isize {
        let (p0, p1, p2, p3) = (at(s - 1), at(s), at(s + 1), at(s + 2));
        for k in 0..SUBDIVISIONS {
            let t = k as f64 / SUBDIVISIONS as f64;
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
        let l = distance(a, b).max(1e-12);
        Point::new(-(b.y - a.y) / l, (b.x - a.x) / l)
    };
    let n = line.len();
    let mut along = 0.0;
    let mut sides = Vec::with_capacity(n);
    for i in 0..n {
        if i > 0 {
            along += distance(line[i - 1], line[i]);
        }
        let before = (i > 0).then(|| normal(line[i - 1], line[i]));
        let after = (i + 1 < n).then(|| normal(line[i], line[i + 1]));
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
    let mut out = Vec::with_capacity((n - 1) * 6);
    for w in sides.windows(2) {
        let ((l0, r0), (l1, r1)) = (w[0], w[1]);
        out.extend([l0, r0, l1, l1, r0, r1]);
    }
    out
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
            best = Some((d, along + distance(a, q), cross.signum()));
        }
        along += distance(a, b);
    }
    best
}

/// Adds a path through `points` (one undo step).
pub fn add_path(
    editor: &mut SceneEditor,
    ids: &mut dyn IdGenerator,
    points: Vec<Point>,
    width: f64,
    texture: ContentHash,
) -> Result<PathId, CommandError> {
    let id = PathId(ids.next_id());
    let path = Path {
        id,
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

/// The topmost path covering `p` (or within `reach` of its edge).
pub fn path_at(scene: &Scene, p: Point, reach: f64) -> Option<PathId> {
    scene
        .paths
        .iter()
        .rev()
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
        .map(|(i, q)| (i, distance(*q, p)))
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
        assert_eq!(line.len(), 2 * SUBDIVISIONS + 1);
        for p in &pts {
            assert!(line.iter().any(|q| distance(*p, *q) < 1e-9), "{p:?}");
        }
        assert_eq!(centerline(&road(pts.clone(), false)), pts);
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
        let id = add_path(doc.editor_mut(), &mut ids, pts, 2.0, texture()).unwrap();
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
