//! Use case: breaking an object into pieces (ADR-0047). A seeded crack
//! network — radial and ring cracks around impact points, or a drawn crack
//! line with branches — is made jagged and cut out of the object's image
//! (or its current clip, so pieces break again). Each piece is the same
//! asset with a clip polygon; the original is replaced in one undo step.

use std::f64::consts::TAU;

use i_overlay::{core::fill_rule::FillRule, float::slice::FloatSlice};
use mapsloth_domain::{
    command::{Command, CommandError, CompositeCommand, PlaceObjectCommand, RemoveObjectCommand},
    geometry::Point,
    id::ObjectId,
    scene::PlacedObject,
};

use crate::{
    editor::SceneEditor,
    ports::{AssetLookup, IdGenerator},
    scatter::Rng,
};

/// Where the object breaks, in map coordinates.
#[derive(Debug, Clone, PartialEq)]
pub enum Cut {
    /// Points struck: cracks radiate from them, small shards near them.
    Impacts(Vec<Point>),
    /// A crack line (at least two points) the object splits along.
    Line(Vec<Point>),
}

/// How it breaks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BreakOptions {
    /// Roughly how many pieces (3 to 40).
    pub pieces: u32,
    /// 0..=1: how jagged the cracks are.
    pub roughness: f64,
    /// The crack pattern; another seed gives another pattern.
    pub seed: u64,
}

impl Default for BreakOptions {
    fn default() -> Self {
        Self {
            pieces: 8,
            roughness: 0.5,
            seed: 1,
        }
    }
}

/// Smallest piece kept, as a share of the broken area.
const MIN_PIECE: f64 = 0.0005;

/// Cracks are built in object units where the image's longer side is 1, so
/// angles look right on non-square assets; clips are in image units.
struct Space {
    w: f64,
    h: f64,
}

impl Space {
    fn of(base: Point) -> Self {
        let longer = base.x.max(base.y).max(f64::EPSILON);
        Self {
            w: base.x / longer,
            h: base.y / longer,
        }
    }

    fn image_to_space(&self, p: Point) -> [f64; 2] {
        [p.x * self.w, p.y * self.h]
    }

    fn space_to_image(&self, p: [f64; 2]) -> Point {
        Point::new(p[0] / self.w, p[1] / self.h)
    }
}

fn between(rng: &mut Rng, a: f64, b: f64) -> f64 {
    a + (b - a) * rng.unit()
}

fn along(p: [f64; 2], angle: f64, length: f64) -> [f64; 2] {
    [p[0] + angle.cos() * length, p[1] + angle.sin() * length]
}

/// Radial cracks from each impact and ring cracks between them.
fn impact_cracks(impacts: &[[f64; 2]], pieces: u32, rng: &mut Rng) -> Vec<Vec<[f64; 2]>> {
    let mut cracks = Vec::new();
    let per = (f64::from(pieces) / impacts.len().max(1) as f64).max(2.0);
    for &c in impacts {
        let radials = (per * 0.6).round().clamp(3.0, 14.0) as usize;
        // A few cracks run to the edge; the others stop near the impact, so
        // the far side stays in large pieces.
        let long = (2.0 + per / 6.0).round().min(radials as f64) as usize;
        let ring = between(rng, 0.12, 0.2);
        let rings = if per >= 10.0 { 2 } else { 1 };
        let start = rng.unit() * TAU;
        let step = TAU / radials as f64;
        let angles: Vec<f64> = (0..radials)
            .map(|i| start + step * (i as f64 + between(rng, -0.3, 0.3)))
            .collect();
        let mut order: Vec<usize> = (0..radials).collect();
        // Which ones are long: spread around the circle.
        order.sort_by_key(|i| (i * long) % radials);
        for (k, &angle) in angles.iter().enumerate() {
            let is_long = order.iter().take(long).any(|&i| i == k);
            let length = if is_long {
                2.0
            } else {
                ring * (rings as f64 + between(rng, 0.3, 0.9))
            };
            cracks.push(vec![c, along(c, angle, length)]);
        }
        // Ring cracks join neighbouring radials (overshooting a little so
        // they cross them and close the shards).
        for r in 1..=rings {
            for k in 0..radials {
                if rng.unit() < 0.2 {
                    continue;
                }
                let (a0, a1) = (angles[k], angles[k] + step * 1.0);
                let a1 = if k + 1 < radials { angles[k + 1] } else { a1 };
                let radius = ring * r as f64 * between(rng, 0.8, 1.2);
                let over = step * 0.15;
                let n = 4;
                let arc: Vec<[f64; 2]> = (0..=n)
                    .map(|i| {
                        let t = i as f64 / n as f64;
                        let a = a0 - over + (a1 - a0 + 2.0 * over) * t;
                        along(c, a, radius * between(rng, 0.93, 1.07))
                    })
                    .collect();
                cracks.push(arc);
            }
        }
    }
    cracks
}

/// The crack line, extended past the object, with branches off it.
fn line_cracks(line: &[[f64; 2]], pieces: u32, rng: &mut Rng) -> Vec<Vec<[f64; 2]>> {
    let mut main = line.to_vec();
    let n = main.len();
    let extend = |a: [f64; 2], b: [f64; 2]| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = dx.hypot(dy).max(f64::EPSILON);
        [b[0] + dx / l * 2.0, b[1] + dy / l * 2.0]
    };
    main[0] = extend(line[1], line[0]);
    main[n - 1] = extend(line[n - 2], line[n - 1]);
    let mut cracks = vec![main.clone()];
    let branches = (f64::from(pieces) / 2.5).round().clamp(0.0, 10.0) as usize;
    for _ in 0..branches {
        // Somewhere on the drawn part of the line.
        let seg = (rng.unit() * (n - 1) as f64) as usize % (n - 1);
        let t = between(rng, 0.1, 0.9);
        let (a, b) = (line[seg], line[seg + 1]);
        let at = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
        let dir = (b[1] - a[1]).atan2(b[0] - a[0]);
        let side = if rng.unit() < 0.5 { 1.0 } else { -1.0 };
        let angle = dir + side * between(rng, 0.5, 1.2);
        let length = between(rng, 0.15, 0.7);
        cracks.push(vec![at, along(at, angle, length)]);
    }
    cracks
}

/// `crack` subdivided and displaced sideways (a damped random walk), so
/// it looks broken rather than cut; the ends stay where they are.
fn jag(crack: &[[f64; 2]], roughness: f64, rng: &mut Rng) -> Vec<[f64; 2]> {
    const STEP: f64 = 1.0 / 40.0;
    let amplitude = roughness.clamp(0.0, 1.0) * 0.012;
    let mut out = vec![crack[0]];
    let mut offset = 0.0;
    for w in crack.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let length = dx.hypot(dy);
        let steps = ((length / STEP).ceil() as usize).clamp(1, 400);
        let normal = [
            -dy / length.max(f64::EPSILON),
            dx / length.max(f64::EPSILON),
        ];
        for i in 1..=steps {
            let t = i as f64 / steps as f64;
            offset = offset * 0.6 + between(rng, -1.0, 1.0) * amplitude;
            out.push([
                a[0] + dx * t + normal[0] * offset,
                a[1] + dy * t + normal[1] * offset,
            ]);
        }
    }
    if let (Some(last), Some(&end)) = (out.last_mut(), crack.last()) {
        *last = end;
    }
    out
}

/// Area of a contour (absolute, shoelace).
fn area(contour: &[[f64; 2]]) -> f64 {
    let n = contour.len();
    (0..n)
        .map(|i| {
            let (a, b) = (contour[i], contour[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
        .abs()
        / 2.0
}

/// One closed ring for a shape with holes: the holes are joined to the
/// outline by bridges walked there and back, which the even-odd rule
/// cancels out.
fn single_ring(shape: &[Vec<[f64; 2]>]) -> Vec<[f64; 2]> {
    let mut ring = shape[0].clone();
    let anchor = ring[0];
    for hole in &shape[1..] {
        ring.push(anchor);
        ring.extend(hole.iter().copied());
        ring.push(hole[0]);
        ring.push(anchor);
    }
    ring
}

/// The pieces `object` (with `base` its asset's size) breaks into, as clip
/// polygons in image coordinates; empty if the cut doesn't split it.
pub fn fracture(
    object: &PlacedObject,
    base: Point,
    cut: &Cut,
    options: BreakOptions,
) -> Vec<Vec<Point>> {
    let space = Space::of(base);
    let whole = vec![
        Point::new(0.0, 0.0),
        Point::new(1.0, 0.0),
        Point::new(1.0, 1.0),
        Point::new(0.0, 1.0),
    ];
    let domain: Vec<[f64; 2]> = object
        .clip
        .as_ref()
        .unwrap_or(&whole)
        .iter()
        .map(|&p| space.image_to_space(p))
        .collect();
    let to_space = |p: Point| space.image_to_space(object.transform.image_coords(base, p));
    // Cut points far outside the object (or not numbers at all) can't
    // split it, and would overflow the slicing's integer space.
    let (lo, hi) = domain
        .iter()
        .fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), p| {
            (
                [lo[0].min(p[0]), lo[1].min(p[1])],
                [hi[0].max(p[0]), hi[1].max(p[1])],
            )
        });
    let reach = 10.0 * (hi[0] - lo[0]).max(hi[1] - lo[1]);
    let near = |p: &[f64; 2]| {
        p.iter().all(|v| v.is_finite())
            && (lo[0] - reach..=hi[0] + reach).contains(&p[0])
            && (lo[1] - reach..=hi[1] + reach).contains(&p[1])
    };
    let points = match cut {
        Cut::Impacts(points) | Cut::Line(points) => points,
    };
    if !points.iter().all(|&p| near(&to_space(p))) {
        return Vec::new();
    }
    let mut rng = Rng::new(options.seed ^ 0x9e37_79b9_7f4a_7c15);
    let pieces = options.pieces.clamp(2, 60);
    let cracks = match cut {
        Cut::Impacts(points) if !points.is_empty() => {
            let impacts: Vec<[f64; 2]> = points.iter().map(|&p| to_space(p)).collect();
            impact_cracks(&impacts, pieces, &mut rng)
        }
        Cut::Line(points) if points.len() >= 2 => {
            let line: Vec<[f64; 2]> = points.iter().map(|&p| to_space(p)).collect();
            line_cracks(&line, pieces, &mut rng)
        }
        _ => return Vec::new(),
    };
    let jagged: Vec<Vec<[f64; 2]>> = cracks
        .iter()
        .map(|c| jag(c, options.roughness, &mut rng))
        .collect();
    let shapes = domain.slice_by_as::<i64>(&jagged, FillRule::EvenOdd);
    let total = area(&domain).max(f64::EPSILON);
    let out: Vec<Vec<Point>> = shapes
        .iter()
        .filter(|s| !s.is_empty() && area(&s[0]) / total >= MIN_PIECE)
        .map(|s| {
            single_ring(s)
                .into_iter()
                .map(|p| space.space_to_image(p))
                .collect()
        })
        .collect();
    if out.len() < 2 { Vec::new() } else { out }
}

/// The pieces' outlines on the map (for previews).
pub fn piece_outlines(
    object: &PlacedObject,
    base: Point,
    cut: &Cut,
    options: BreakOptions,
) -> Vec<Vec<Point>> {
    fracture(object, base, cut, options)
        .into_iter()
        .map(|clip| {
            clip.into_iter()
                .map(|uv| object.transform.image_point(base, uv))
                .collect()
        })
        .collect()
}

/// Breaks object `id` as `cut` and `options` say: the pieces (new ids,
/// same asset, layer, placement and look) take its place in the draw
/// order. One undo step; returns the pieces (none if it didn't split).
pub fn break_object(
    editor: &mut SceneEditor,
    ids: &mut dyn IdGenerator,
    assets: &dyn AssetLookup,
    id: ObjectId,
    cut: &Cut,
    options: BreakOptions,
) -> Result<Vec<ObjectId>, CommandError> {
    let scene = editor.scene();
    let index = scene
        .object_index(id)
        .ok_or(CommandError::UnknownObject(id))?;
    let object = scene.objects[index].clone();
    let clips = fracture(&object, assets.base_size(&object.asset), cut, options);
    if clips.is_empty() {
        return Ok(Vec::new());
    }
    let mut commands: Vec<Box<dyn Command>> = vec![Box::new(RemoveObjectCommand { id })];
    let mut pieces = Vec::with_capacity(clips.len());
    for (k, clip) in clips.into_iter().enumerate() {
        let piece = PlacedObject {
            id: ObjectId(ids.next_id()),
            clip: Some(clip),
            ..object.clone()
        };
        pieces.push(piece.id);
        commands.push(Box::new(PlaceObjectCommand {
            object: piece,
            at: Some(index + k),
        }));
    }
    editor.execute(&CompositeCommand {
        label: "break object",
        commands,
    })?;
    Ok(pieces)
}

#[cfg(test)]
mod tests {
    use i_overlay::{
        core::{fill_rule::FillRule, overlay_rule::OverlayRule},
        float::single::SingleFloatOverlay,
    };
    use mapsloth_domain::{
        color::Appearance, geometry::Transform, id::LayerId, scene::ContentHash,
    };

    use super::*;
    use crate::{
        document::{Document, new_scene, place_object},
        ports::{NoAssets, SequentialIdGenerator},
    };

    fn object() -> PlacedObject {
        PlacedObject {
            id: ObjectId(1),
            layer: LayerId(1),
            asset: ContentHash::parse(&format!("sha256-{}", "a".repeat(64))).unwrap(),
            transform: Transform::at(Point::new(5.0, 5.0)),
            appearance: Appearance::default(),
            clip: None,
            opaque: Default::default(),
        }
    }

    fn arrays(p: &[Point]) -> Vec<[f64; 2]> {
        p.iter().map(|p| [p.x, p.y]).collect()
    }

    fn total_area(pieces: &[Vec<Point>]) -> f64 {
        pieces.iter().map(|p| area(&arrays(p))).sum()
    }

    const BASE: Point = Point::new(2.0, 2.0);

    /// Area centroid of a polygon.
    fn centroid(p: &[Point]) -> Point {
        let n = p.len();
        let (mut cx, mut cy, mut a2) = (0.0, 0.0, 0.0);
        for i in 0..n {
            let (a, b) = (p[i], p[(i + 1) % n]);
            let cross = a.x * b.y - b.x * a.y;
            cx += (a.x + b.x) * cross;
            cy += (a.y + b.y) * cross;
            a2 += cross;
        }
        Point::new(cx / (3.0 * a2), cy / (3.0 * a2))
    }

    #[test]
    fn impacts_shatter_into_pieces_that_tile_the_object() {
        let cut = Cut::Impacts(vec![Point::new(4.6, 4.7)]);
        let options = BreakOptions {
            pieces: 12,
            roughness: 0.6,
            seed: 7,
        };
        let pieces = fracture(&object(), BASE, &cut, options);
        assert!(pieces.len() >= 5, "{} pieces", pieces.len());
        let sum = total_area(&pieces);
        assert!((sum - 1.0).abs() < 0.01, "pieces cover the image: {sum}");
        // No two pieces overlap.
        for i in 0..pieces.len() {
            for j in i + 1..pieces.len() {
                let both = arrays(&pieces[i]).overlay(
                    &arrays(&pieces[j]),
                    OverlayRule::Intersect,
                    FillRule::EvenOdd,
                );
                let shared: f64 = both.iter().map(|s| area(&s[0])).sum();
                assert!(shared < 1e-4, "pieces {i} and {j} overlap by {shared}");
            }
        }
        assert_eq!(
            fracture(&object(), BASE, &cut, options),
            pieces,
            "the same seed gives the same pieces"
        );
        let other = BreakOptions { seed: 8, ..options };
        assert_ne!(fracture(&object(), BASE, &cut, other), pieces);
    }

    #[test]
    fn shards_are_smaller_near_the_impact() {
        // Impact at the image's top-left quarter.
        let cut = Cut::Impacts(vec![Point::new(4.5, 4.5)]);
        let pieces = fracture(&object(), BASE, &cut, BreakOptions::default());
        let impact = Point::new(0.25, 0.25);
        let (mut near, mut far) = (Vec::new(), Vec::new());
        for p in &pieces {
            let c = centroid(p);
            let a = area(&arrays(p));
            if (c.x - impact.x).hypot(c.y - impact.y) < 0.3 {
                near.push(a);
            } else {
                far.push(a);
            }
        }
        let largest_near = near.iter().copied().fold(0.0, f64::max);
        let largest_far = far.iter().copied().fold(0.0, f64::max);
        assert!(largest_far > largest_near, "{near:?} vs {far:?}");
    }

    #[test]
    fn a_line_splits_it_and_a_piece_breaks_within_itself() {
        let cut = Cut::Line(vec![Point::new(4.0, 4.2), Point::new(6.0, 5.8)]);
        let options = BreakOptions {
            pieces: 3,
            roughness: 0.4,
            seed: 3,
        };
        let pieces = fracture(&object(), BASE, &cut, options);
        assert!(pieces.len() >= 2);
        assert!((total_area(&pieces) - 1.0).abs() < 0.01);

        let mut piece = object();
        piece.clip = Some(pieces[0].clone());
        let piece_area = area(&arrays(&pieces[0]));
        let center = piece.outline(BASE).iter().fold(Point::default(), |a, q| {
            let n = pieces[0].len() as f64;
            Point::new(a.x + q.x / n, a.y + q.y / n)
        });
        let again = fracture(&piece, BASE, &Cut::Impacts(vec![center]), options);
        if !again.is_empty() {
            assert!((total_area(&again) - piece_area).abs() < 0.01 * piece_area.max(0.01));
        }
    }

    #[test]
    fn a_line_beside_the_object_breaks_nothing() {
        let cut = Cut::Line(vec![Point::new(20.0, 20.0), Point::new(21.0, 20.0)]);
        let options = BreakOptions {
            pieces: 2,
            ..BreakOptions::default()
        };
        // Branches are short; the main line is far away.
        let pieces = fracture(&object(), BASE, &cut, options);
        assert!(pieces.is_empty(), "{} pieces", pieces.len());
    }

    #[test]
    fn cut_points_far_away_break_nothing() {
        for cut in [
            Cut::Impacts(vec![Point::new(1e308, 1e308)]),
            Cut::Impacts(vec![Point::new(5.0, 5.0), Point::new(1e4, -1e4)]),
            Cut::Line(vec![Point::new(-1e308, 5.0), Point::new(1e308, 5.0)]),
            Cut::Impacts(vec![Point::new(f64::NAN, 5.0)]),
        ] {
            assert!(fracture(&object(), BASE, &cut, BreakOptions::default()).is_empty());
        }
    }

    #[test]
    fn breaking_replaces_the_object_in_place_in_one_step() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let layer = doc.object_layer().unwrap();
        let asset = ContentHash::parse(&format!("sha256-{}", "b".repeat(64))).unwrap();
        let mut place = |doc: &mut Document, x| {
            place_object(
                doc.editor_mut(),
                &mut ids,
                layer,
                asset.clone(),
                Transform::at(Point::new(x, 3.0)),
                Appearance::default(),
            )
            .unwrap()
        };
        let below = place(&mut doc, 3.0);
        let target = place(&mut doc, 3.2);
        let above = place(&mut doc, 3.4);
        let before = doc.scene().clone();
        let mut ids = SequentialIdGenerator::default();
        let cut = Cut::Line(vec![Point::new(2.5, 2.5), Point::new(3.9, 3.5)]);
        let pieces = break_object(
            doc.editor_mut(),
            &mut ids,
            &NoAssets,
            target,
            &cut,
            BreakOptions::default(),
        )
        .unwrap();
        assert!(pieces.len() >= 2);
        let order: Vec<ObjectId> = doc.scene().objects.iter().map(|o| o.id).collect();
        assert_eq!(order.first(), Some(&below));
        assert_eq!(order.last(), Some(&above), "pieces sit where it was");
        assert!(doc.scene().object(target).is_none());
        assert!(doc.scene().object(pieces[0]).unwrap().clip.is_some());
        doc.editor_mut().undo().unwrap();
        assert_eq!(doc.scene(), &before, "one undo step");
    }
}
