//! Growing and shrinking the map at any side (`ResizeMapCommand::shifted`),
//! and what would end up outside it, so removing cells never surprises.

use mapsloth_domain::{
    geometry::{Point, Rect},
    portal::Target,
    scene::Scene,
};

/// A side of the map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// The left edge (x = 0).
    Left,
    /// The right edge.
    Right,
    /// The top edge (y = 0).
    Top,
    /// The bottom edge.
    Bottom,
}

/// The new size and how far content moves when `cells` are added at `side`
/// (negative: removed) of a map of `size`.
pub fn change(size: Point, side: Side, cells: f64) -> (Point, Point) {
    match side {
        Side::Left => (Point::new(size.x + cells, size.y), Point::new(cells, 0.0)),
        Side::Right => (Point::new(size.x + cells, size.y), Point::default()),
        Side::Top => (Point::new(size.x, size.y + cells), Point::new(0.0, cells)),
        Side::Bottom => (Point::new(size.x, size.y + cells), Point::default()),
    }
}

/// How many elements of each kind would lie (partly) outside a map of
/// `size` after its content moved by `offset`, on every level.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Outside {
    /// Placed objects (by their position).
    pub objects: usize,
    /// Floor fills.
    pub floors: usize,
    /// Paths.
    pub paths: usize,
    /// Liquid areas.
    pub liquids: usize,
    /// Walls (with their doors).
    pub walls: usize,
    /// Lights.
    pub lights: usize,
    /// Notes.
    pub notes: usize,
    /// Portals (entrance or same-map target).
    pub portals: usize,
}

impl Outside {
    /// Nothing would be outside.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// E.g. "4 objects, 1 wall and 2 lights"; empty if nothing.
    pub fn describe(&self) -> String {
        let parts: Vec<String> = [
            (self.objects, "object", "objects"),
            (self.floors, "floor", "floors"),
            (self.paths, "path", "paths"),
            (self.liquids, "liquid area", "liquid areas"),
            (self.walls, "wall", "walls"),
            (self.lights, "light", "lights"),
            (self.notes, "note", "notes"),
            (self.portals, "portal", "portals"),
        ]
        .into_iter()
        .filter(|(n, _, _)| *n > 0)
        .map(|(n, one, many)| format!("{n} {}", if n == 1 { one } else { many }))
        .collect();
        match parts.split_last() {
            None => String::new(),
            Some((last, [])) => last.clone(),
            Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        }
    }
}

/// What would lie outside a map of `size` after its content moved by
/// `offset` (see [`change`]).
pub fn outside(scene: &Scene, size: Point, offset: Point) -> Outside {
    let out = |p: &Point| {
        let (x, y) = (p.x + offset.x, p.y + offset.y);
        !(0.0..=size.x).contains(&x) || !(0.0..=size.y).contains(&y)
    };
    let any = |points: &[Point]| points.iter().any(out);
    let rect = |r: &Rect| out(&r.min) || out(&r.max);
    let mut o = Outside::default();
    let levels = std::iter::once((&scene.objects, &scene.fills, &scene.paths, &scene.fluids))
        .chain(
            scene
                .other_levels
                .iter()
                .map(|l| (&l.objects, &l.fills, &l.paths, &l.fluids)),
        );
    for (objects, fills, paths, fluids) in levels {
        o.objects += objects
            .iter()
            .filter(|x| out(&x.transform.position))
            .count();
        o.floors += fills.iter().filter(|f| any(&f.polygon)).count();
        o.paths += paths.iter().filter(|p| any(&p.points)).count();
        o.liquids += fluids.iter().filter(|f| any(&f.polygon)).count();
    }
    o.walls = scene.walls.iter().filter(|w| any(&w.points)).count();
    o.lights = scene.lights.iter().filter(|l| out(&l.position)).count();
    o.notes = scene.notes.iter().filter(|n| out(&n.position)).count();
    o.portals = scene
        .portals
        .iter()
        .filter(|p| rect(&p.anchor.rect) || matches!(&p.target, Target::Here(a) if rect(&a.rect)))
        .count();
    o
}

#[cfg(test)]
mod tests {
    use mapsloth_domain::{
        geometry::Transform,
        id::{LayerId, ObjectId, SceneId, WallId},
        scene::{ContentHash, Grid, Layer, LayerKind, PlacedObject},
        wall::{Blocking, Wall},
    };

    use super::*;

    fn scene() -> Scene {
        let mut s = Scene::new(
            SceneId(1),
            "test",
            Grid::default(),
            Point::new(10.0, 10.0),
            vec![Layer::new(LayerId(1), "Objects", LayerKind::Objects)],
        );
        s.objects.push(PlacedObject {
            id: ObjectId(1),
            layer: LayerId(1),
            asset: ContentHash::parse(&format!("sha256-{}", "a".repeat(64))).unwrap(),
            transform: Transform::at(Point::new(1.5, 5.0)),
            appearance: Default::default(),
            clip: None,
            opaque: Default::default(),
        });
        s.walls.push(Wall {
            id: WallId(1),
            points: vec![Point::new(1.0, 1.0), Point::new(8.0, 1.0)],
            blocks: Blocking::WALL,
            levels: Vec::new(),
            style: None,
            thickness: None,
            shadow: false,
            one_way: None,
            proximity: None,
            opaque: Default::default(),
        });
        s
    }

    #[test]
    fn removing_cells_at_a_side_reports_what_would_be_outside() {
        let s = scene();
        let (size, offset) = change(s.size, Side::Left, -2.0);
        assert_eq!(
            (size, offset),
            (Point::new(8.0, 10.0), Point::new(-2.0, 0.0))
        );
        let o = outside(&s, size, offset);
        assert_eq!((o.objects, o.walls), (1, 1));
        assert_eq!(o.describe(), "1 object and 1 wall");
        let (size, offset) = change(s.size, Side::Bottom, -4.0);
        assert!(outside(&s, size, offset).is_empty());
        let (size, offset) = change(s.size, Side::Top, 3.0);
        assert!(
            outside(&s, size, offset).is_empty(),
            "growing leaves everything inside"
        );
    }
}
