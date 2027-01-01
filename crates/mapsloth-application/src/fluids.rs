//! Use case: painting and erasing liquids with a brush (Liquid tool).
//!
//! Fluid areas are stored as polygons with holes (spec `fluids`). For
//! painting, the areas of one kind become a smooth field over the map (0 =
//! dry, 1 = wet, 0.5 on the shore): a brush dab is a union (add) or
//! subtraction (erase) with a soft circle, and the field's 0.5 contour
//! (marching squares) gives the new polygons with holes. The same field
//! draws soft shores in the renderer and the bake.

use std::collections::HashMap;

use mapsloth_domain::{
    command::{CommandError, CompositeCommand, SetFluidsCommand},
    fluid::{Fluid, FluidKind, ring_contains},
    geometry::Point,
    id::{FluidId, LayerId},
    opaque::Opaque,
    scene::Scene,
    wall::closest_on_segment,
};

use crate::{editor::SceneEditor, ports::IdGenerator};

/// Field samples per grid cell along each axis.
pub const SAMPLES_PER_CELL: f64 = 4.0;
/// Field change per grid unit across a shore (1.0 = from wet to dry over
/// one cell).
const SLOPE: f64 = 1.0;
/// Dry samples around the map, so every contour closes.
const PAD: usize = 1;
/// Depth of new fluid areas, in the grid's unit.
pub const DEFAULT_DEPTH: f64 = 1.5;

/// The smooth wet/dry field of one or more fluid kinds over the map.
#[derive(Debug, Clone, PartialEq)]
pub struct FluidField {
    /// Samples along x (including the padding).
    pub width: usize,
    /// Samples along y (including the padding).
    pub height: usize,
    /// Row-major values, 0..=1.
    pub values: Vec<f32>,
}

impl FluidField {
    /// An empty (dry) field for a map of `size` cells.
    pub fn dry(size: Point) -> Self {
        let width = (size.x.max(0.0) * SAMPLES_PER_CELL).ceil() as usize + 1 + 2 * PAD;
        let height = (size.y.max(0.0) * SAMPLES_PER_CELL).ceil() as usize + 1 + 2 * PAD;
        Self {
            width,
            height,
            values: vec![0.0; width * height],
        }
    }

    /// World position of sample `(x, y)`.
    pub fn position(&self, x: usize, y: usize) -> Point {
        Point::new(
            (x as f64 - PAD as f64) / SAMPLES_PER_CELL,
            (y as f64 - PAD as f64) / SAMPLES_PER_CELL,
        )
    }

    /// The field of `fluids` on a map of `size` cells.
    pub fn of<'a>(size: Point, fluids: impl IntoIterator<Item = &'a Fluid>) -> Self {
        let mut field = Self::dry(size);
        let fluids: Vec<&Fluid> = fluids.into_iter().collect();
        if fluids.is_empty() {
            return field;
        }
        let edges: Vec<(Point, Point)> = fluids
            .iter()
            .flat_map(|f| std::iter::once(&f.polygon).chain(&f.holes))
            .flat_map(|ring| (0..ring.len()).map(move |i| (ring[i], ring[(i + 1) % ring.len()])))
            .collect();
        // Only samples near an edge need the (costly) distance.
        let reach = 0.5 / SLOPE;
        for y in 0..field.height {
            for x in 0..field.width {
                let p = field.position(x, y);
                let inside = fluids.iter().any(|f| f.contains(p));
                let d = edges
                    .iter()
                    .map(|(a, b)| closest_on_segment(p, *a, *b).1)
                    .fold(reach, f64::min);
                let sd = if inside { d } else { -d };
                field.values[y * field.width + x] = (0.5 + sd * SLOPE).clamp(0.0, 1.0) as f32;
            }
        }
        field
    }

    /// The field of all fluids of `kind` on `layer` in `scene`.
    pub fn of_kind(scene: &Scene, kind: &FluidKind, layer: Option<LayerId>) -> Self {
        Self::of(
            scene.size,
            scene.fluids_on(layer).filter(|f| f.kind == *kind),
        )
    }

    /// The value at world position `p`, bilinearly interpolated.
    pub fn at(&self, p: Point) -> f32 {
        let x = (p.x * SAMPLES_PER_CELL + PAD as f64).clamp(0.0, (self.width - 1) as f64);
        let y = (p.y * SAMPLES_PER_CELL + PAD as f64).clamp(0.0, (self.height - 1) as f64);
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(self.height - 1));
        let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
        let v = |x: usize, y: usize| self.values[y * self.width + x];
        let top = v(x0, y0) + (v(x1, y0) - v(x0, y0)) * fx;
        let bottom = v(x0, y1) + (v(x1, y1) - v(x0, y1)) * fx;
        top + (bottom - top) * fy
    }

    /// Adds (or with `erase`, removes) a soft circle.
    pub fn dab(&mut self, center: Point, radius: f64, erase: bool) {
        let r = radius + 1.0;
        let to_sample = |v: f64| v * SAMPLES_PER_CELL + PAD as f64;
        let x0 = to_sample(center.x - r).floor().max(1.0) as usize;
        let x1 = (to_sample(center.x + r).ceil() as usize).min(self.width - 2);
        let y0 = to_sample(center.y - r).floor().max(1.0) as usize;
        let y1 = (to_sample(center.y + r).ceil() as usize).min(self.height - 2);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let p = self.position(x, y);
                let d = (p.x - center.x).hypot(p.y - center.y);
                let circle = (0.5 + (radius - d) * SLOPE).clamp(0.0, 1.0) as f32;
                let v = &mut self.values[y * self.width + x];
                *v = if erase {
                    v.min(1.0 - circle)
                } else {
                    v.max(circle)
                };
            }
        }
    }

    /// Closed outlines of the wet area (the 0.5 contour), in world units.
    pub fn contours(&self) -> Vec<Vec<Point>> {
        // Crossing points live on grid edges: (x, y, 0) = horizontal edge
        // from sample (x, y) to (x + 1, y); (x, y, 1) = vertical edge down.
        type Edge = (usize, usize, u8);
        let v = |x: usize, y: usize| self.values[y * self.width + x];
        let cross = |e: Edge| -> Point {
            let (x, y, dir) = e;
            let (a, b, q) = if dir == 0 {
                (v(x, y), v(x + 1, y), self.position(x + 1, y))
            } else {
                (v(x, y), v(x, y + 1), self.position(x, y + 1))
            };
            let p = self.position(x, y);
            let t = ((0.5 - a) / (b - a)).clamp(0.0, 1.0) as f64;
            Point::new(p.x + (q.x - p.x) * t, p.y + (q.y - p.y) * t)
        };
        let mut segments: Vec<(Edge, Edge)> = Vec::new();
        for y in 0..self.height - 1 {
            for x in 0..self.width - 1 {
                let wet = |x, y| v(x, y) >= 0.5;
                let case = wet(x, y) as u8
                    | (wet(x + 1, y) as u8) << 1
                    | (wet(x + 1, y + 1) as u8) << 2
                    | (wet(x, y + 1) as u8) << 3;
                let (top, right, bottom, left) =
                    ((x, y, 0), (x + 1, y, 1), (x, y + 1, 0), (x, y, 1));
                let center_wet =
                    (v(x, y) + v(x + 1, y) + v(x + 1, y + 1) + v(x, y + 1)) / 4.0 >= 0.5;
                let pairs: &[(Edge, Edge)] = match case {
                    1 | 14 => &[(top, left)],
                    2 | 13 => &[(top, right)],
                    3 | 12 => &[(left, right)],
                    4 | 11 => &[(right, bottom)],
                    6 | 9 => &[(top, bottom)],
                    7 | 8 => &[(left, bottom)],
                    // Saddles: the center decides which corners connect.
                    5 if center_wet => &[(top, right), (bottom, left)],
                    5 => &[(top, left), (right, bottom)],
                    10 if center_wet => &[(top, left), (right, bottom)],
                    10 => &[(top, right), (bottom, left)],
                    _ => &[],
                };
                segments.extend_from_slice(pairs);
            }
        }
        // Chain segments into loops: every crossing point joins two segments.
        let mut at: HashMap<Edge, Vec<usize>> = HashMap::new();
        for (i, (a, b)) in segments.iter().enumerate() {
            at.entry(*a).or_default().push(i);
            at.entry(*b).or_default().push(i);
        }
        let mut used = vec![false; segments.len()];
        let mut loops = Vec::new();
        for first in 0..segments.len() {
            if used[first] {
                continue;
            }
            used[first] = true;
            let (start, mut current) = segments[first];
            let mut ring = vec![cross(start)];
            while current != start {
                ring.push(cross(current));
                let next = at[&current].iter().copied().find(|s| !used[*s]);
                let Some(next) = next else { break };
                used[next] = true;
                let (a, b) = segments[next];
                current = if a == current { b } else { a };
            }
            if ring.len() >= 3 {
                loops.push(ring);
            }
        }
        loops
    }
}

/// Twice the signed area of a ring.
fn area2(ring: &[Point]) -> f64 {
    (0..ring.len())
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            a.x * b.y - b.x * a.y
        })
        .sum()
}

/// Douglas–Peucker simplification of a closed ring.
fn simplify(ring: &[Point], tolerance: f64) -> Vec<Point> {
    fn keep(points: &[Point], tolerance: f64, out: &mut Vec<Point>) {
        let (a, b) = (points[0], points[points.len() - 1]);
        let (index, distance) = points[1..points.len() - 1]
            .iter()
            .enumerate()
            .map(|(i, p)| (i + 1, closest_on_segment(*p, a, b).1))
            .fold((0, 0.0), |best, x| if x.1 > best.1 { x } else { best });
        if distance > tolerance {
            keep(&points[..=index], tolerance, out);
            out.pop();
            keep(&points[index..], tolerance, out);
        } else {
            out.push(a);
            out.push(b);
        }
    }
    if ring.len() < 4 {
        return ring.to_vec();
    }
    // Split the ring at its farthest point from the first one.
    let far = (1..ring.len())
        .max_by(|i, j| {
            let d = |k: usize| (ring[k].x - ring[0].x).hypot(ring[k].y - ring[0].y);
            d(*i).total_cmp(&d(*j))
        })
        .unwrap_or(1);
    let mut closed: Vec<Point> = ring.to_vec();
    closed.push(ring[0]);
    let mut out = Vec::new();
    keep(&closed[..=far], tolerance, &mut out);
    out.pop();
    keep(&closed[far..], tolerance, &mut out);
    out.pop();
    out
}

/// Outlines with their holes from loose contour loops (by nesting depth).
pub fn shapes(loops: Vec<Vec<Point>>) -> Vec<(Vec<Point>, Vec<Vec<Point>>)> {
    let loops: Vec<Vec<Point>> = loops
        .into_iter()
        .map(|l| simplify(&l, 0.03))
        .filter(|l| l.len() >= 3 && area2(l).abs() / 2.0 >= 0.02)
        .collect();
    let depth = |i: usize| {
        loops
            .iter()
            .enumerate()
            .filter(|(j, other)| *j != i && ring_contains(other, loops[i][0]))
            .count()
    };
    let depths: Vec<usize> = (0..loops.len()).map(depth).collect();
    let mut outers: Vec<(Vec<Point>, Vec<Vec<Point>>)> = Vec::new();
    let mut outer_index: Vec<Option<usize>> = vec![None; loops.len()];
    for (i, l) in loops.iter().enumerate() {
        if depths[i].is_multiple_of(2) {
            outer_index[i] = Some(outers.len());
            outers.push((l.clone(), Vec::new()));
        }
    }
    for (i, l) in loops.iter().enumerate() {
        if !depths[i].is_multiple_of(2) {
            // The hole belongs to the deepest outline containing it.
            let parent = (0..loops.len())
                .filter(|j| depths[*j] + 1 == depths[i] && ring_contains(&loops[*j], l[0]))
                .find_map(|j| outer_index[j]);
            if let Some(p) = parent {
                outers[p].1.push(l.clone());
            }
        }
    }
    outers
}

/// A liquid brush dab.
#[derive(Debug, Clone, PartialEq)]
pub struct LiquidBrush {
    /// Center in grid units.
    pub center: Point,
    /// Radius in grid units.
    pub radius: f64,
    /// Kind painted.
    pub kind: FluidKind,
    /// The layer painted on (`None`: the ground).
    pub layer: Option<LayerId>,
    /// Remove instead of add.
    pub erase: bool,
}

/// Applies `brush` to `field` (the field of `brush.kind` on `brush.layer`,
/// kept for the whole stroke) and replaces those areas with the new contours.
/// Areas that continue an old one keep its id, depth, flow, tags and
/// unknown fields. One step (within a transaction: part of the stroke).
pub fn paint(
    editor: &mut SceneEditor,
    ids: &mut dyn IdGenerator,
    field: &mut FluidField,
    brush: &LiquidBrush,
) -> Result<(), CommandError> {
    field.dab(brush.center, brush.radius, brush.erase);
    let scene = editor.scene();
    let mut old: Vec<&Fluid> = scene
        .fluids
        .iter()
        .filter(|f| f.kind == brush.kind && f.layer == brush.layer)
        .collect();
    let mut fluids: Vec<Fluid> = scene
        .fluids
        .iter()
        .filter(|f| f.kind != brush.kind || f.layer != brush.layer)
        .cloned()
        .collect();
    for (polygon, holes) in shapes(field.contours()) {
        let continues = old.iter().position(|o| {
            polygon.iter().any(|p| o.contains(*p))
                || o.polygon.iter().any(|p| ring_contains(&polygon, *p))
        });
        let fluid = match continues.map(|i| old.remove(i)) {
            Some(o) => Fluid {
                polygon,
                holes,
                ..o.clone()
            },
            None => Fluid {
                id: FluidId(ids.next_id()),
                layer: brush.layer,
                kind: brush.kind.clone(),
                polygon,
                holes,
                depth: DEFAULT_DEPTH,
                flow: None,
                gameplay: brush.kind.default_gameplay(),
                opaque: Opaque::default(),
            },
        };
        fluids.push(fluid);
    }
    editor.execute(&SetFluidsCommand { fluids })
}

/// Adds `fluid` as it is, above the others. One undo step.
pub fn add(editor: &mut SceneEditor, fluid: Fluid) -> Result<(), CommandError> {
    let mut fluids = editor.scene().fluids.clone();
    fluids.push(fluid);
    editor.execute(&SetFluidsCommand { fluids })
}

/// Removes the area `id`, if it is there. One undo step.
pub fn remove(editor: &mut SceneEditor, id: FluidId) -> Result<(), CommandError> {
    let mut fluids = editor.scene().fluids.clone();
    fluids.retain(|f| f.id != id);
    editor.execute(&SetFluidsCommand { fluids })
}

/// An eraser for every liquid on a layer: the field of each kind there
/// is, kept for a whole stroke.
#[derive(Debug, Clone, PartialEq)]
pub struct LiquidEraser {
    layer: Option<LayerId>,
    fields: Vec<(FluidKind, FluidField)>,
}

impl LiquidEraser {
    /// An eraser for the liquids on `layer` in `scene`.
    pub fn of(scene: &Scene, layer: Option<LayerId>) -> Self {
        let mut kinds: Vec<FluidKind> = Vec::new();
        for f in scene.fluids_on(layer) {
            if !kinds.contains(&f.kind) {
                kinds.push(f.kind.clone());
            }
        }
        let fields = kinds
            .into_iter()
            .map(|k| {
                let field = FluidField::of_kind(scene, &k, layer);
                (k, field)
            })
            .collect();
        Self { layer, fields }
    }
}

/// Erases every liquid of the eraser's layer within `radius` of `center` (a soft circle, like
/// painting). One step per kind (within a transaction: part of the stroke).
pub fn erase(
    editor: &mut SceneEditor,
    ids: &mut dyn IdGenerator,
    eraser: &mut LiquidEraser,
    center: Point,
    radius: f64,
) -> Result<(), CommandError> {
    for (kind, field) in &mut eraser.fields {
        let brush = LiquidBrush {
            center,
            radius,
            kind: kind.clone(),
            layer: eraser.layer,
            erase: true,
        };
        paint(editor, ids, field, &brush)?;
    }
    Ok(())
}

/// Removes all liquid of the current level. One undo step; returns whether
/// there was any.
pub fn remove_all(editor: &mut SceneEditor) -> Result<bool, CommandError> {
    if editor.scene().fluids.is_empty() {
        return Ok(false);
    }
    editor.execute(&CompositeCommand {
        label: "remove liquid",
        commands: vec![Box::new(SetFluidsCommand { fluids: Vec::new() })],
    })?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        document::{Document, new_scene},
        ports::SequentialIdGenerator,
    };

    fn area(ring: &[Point]) -> f64 {
        area2(ring).abs() / 2.0
    }

    #[test]
    fn a_dab_becomes_a_round_pool() {
        let mut field = FluidField::dry(Point::new(20.0, 20.0));
        field.dab(Point::new(10.0, 10.0), 3.0, false);
        let shapes = shapes(field.contours());
        assert_eq!(shapes.len(), 1);
        let (outline, holes) = &shapes[0];
        assert!(holes.is_empty());
        let expected = std::f64::consts::PI * 9.0;
        assert!(
            (area(outline) - expected).abs() < expected * 0.03,
            "{}",
            area(outline)
        );
        assert!(outline.len() < 80, "simplified: {}", outline.len());
    }

    #[test]
    fn erasing_the_middle_makes_a_hole_and_erasing_across_splits() {
        let mut field = FluidField::dry(Point::new(20.0, 20.0));
        field.dab(Point::new(10.0, 10.0), 5.0, false);
        field.dab(Point::new(10.0, 10.0), 1.5, true);
        let ring = shapes(field.contours());
        assert_eq!(ring.len(), 1);
        assert_eq!(ring[0].1.len(), 1, "an island");

        let mut field = FluidField::dry(Point::new(20.0, 20.0));
        for x in [6.0, 8.0, 10.0, 12.0, 14.0] {
            field.dab(Point::new(x, 10.0), 2.0, false);
        }
        // A stroke: dabs a quarter radius apart, like the Liquid tool.
        for i in 0..=32 {
            field.dab(Point::new(10.0, 6.0 + i as f64 * 0.25), 1.0, true);
        }
        assert_eq!(shapes(field.contours()).len(), 2, "cut in two");
    }

    #[test]
    fn pools_at_the_map_edge_close() {
        let mut field = FluidField::dry(Point::new(10.0, 10.0));
        field.dab(Point::new(0.0, 0.0), 3.0, false);
        let shapes = shapes(field.contours());
        assert_eq!(shapes.len(), 1);
        assert!(shapes[0].0.iter().all(|p| p.x >= -0.3 && p.y >= -0.3));
    }

    #[test]
    fn the_field_of_stored_polygons_matches_them() {
        let mut field = FluidField::dry(Point::new(20.0, 20.0));
        field.dab(Point::new(10.0, 10.0), 4.0, false);
        let (polygon, holes) = shapes(field.contours()).remove(0);
        let fluid = Fluid {
            id: FluidId(1),
            layer: None,
            kind: FluidKind::Water,
            polygon,
            holes,
            depth: 1.0,
            flow: None,
            gameplay: Vec::new(),
            opaque: Opaque::default(),
        };
        let rebuilt = FluidField::of(Point::new(20.0, 20.0), [&fluid]);
        assert!(rebuilt.at(Point::new(10.0, 10.0)) > 0.99);
        assert!(rebuilt.at(Point::new(10.0, 14.6)) < 0.01);
        assert!(
            (rebuilt.at(Point::new(10.0, 14.0)) - 0.5).abs() < 0.1,
            "shore at the edge"
        );
    }

    #[test]
    fn strokes_keep_ids_and_properties_and_undo_in_one_step() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let mut field = FluidField::of_kind(doc.scene(), &FluidKind::Lava, None);
        let brush = |x: f64, erase| LiquidBrush {
            center: Point::new(x, 10.0),
            radius: 2.0,
            kind: FluidKind::Lava,
            layer: None,
            erase,
        };
        doc.editor_mut().begin_transaction("paint liquid");
        paint(doc.editor_mut(), &mut ids, &mut field, &brush(10.0, false)).unwrap();
        let id = doc.scene().fluids[0].id;
        assert_eq!(
            doc.scene().fluids[0].gameplay,
            ["difficult-terrain", "damage"]
        );
        paint(doc.editor_mut(), &mut ids, &mut field, &brush(12.0, false)).unwrap();
        doc.editor_mut().commit_transaction();
        assert_eq!(doc.scene().fluids.len(), 1);
        assert_eq!(doc.scene().fluids[0].id, id, "growing keeps the id");
        assert!(doc.scene().fluids[0].contains(Point::new(13.5, 10.0)));

        doc.editor_mut().undo().unwrap();
        assert!(doc.scene().fluids.is_empty(), "one undo step");
    }

    #[test]
    fn the_eraser_takes_every_liquid_and_remove_all_clears_the_level() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        for (kind, x) in [(FluidKind::Water, 6.0), (FluidKind::Lava, 9.0)] {
            let mut field = FluidField::of_kind(doc.scene(), &kind, None);
            let brush = LiquidBrush {
                layer: None,
                center: Point::new(x, 10.0),
                radius: 2.0,
                kind,
                erase: false,
            };
            paint(doc.editor_mut(), &mut ids, &mut field, &brush).unwrap();
        }
        assert_eq!(doc.scene().fluids.len(), 2);
        let painted = doc.scene().clone();

        let mut eraser = LiquidEraser::of(doc.scene(), None);
        doc.editor_mut().begin_transaction("erase liquid");
        for x in [5.0, 6.0, 7.0, 8.0, 9.0, 10.0] {
            erase(
                doc.editor_mut(),
                &mut ids,
                &mut eraser,
                Point::new(x, 10.0),
                2.5,
            )
            .unwrap();
        }
        doc.editor_mut().commit_transaction();
        assert!(doc.scene().fluids.is_empty(), "water and lava are gone");
        doc.editor_mut().undo().unwrap();
        assert_eq!(doc.scene(), &painted, "the stroke is one undo step");

        assert!(remove_all(doc.editor_mut()).unwrap());
        assert!(doc.scene().fluids.is_empty());
        assert!(!remove_all(doc.editor_mut()).unwrap(), "nothing left");
        doc.editor_mut().undo().unwrap();
        assert_eq!(doc.scene(), &painted, "one undo step");
    }
}
