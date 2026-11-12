//! Use case: drawing and editing walls (Wall tool, Select tool). Walls snap
//! together: points join existing wall vertices or land on wall segments
//! (which then get a vertex there), and joined vertices move together.

use mapsloth_domain::{
    command::{
        AddWallCommand, Command, CommandError, CompositeCommand, RemoveDoorCommand,
        RemoveWallCommand, SetDoorCommand, SetWallCommand,
    },
    geometry::Point,
    id::WallId,
    opaque::Opaque,
    scene::Scene,
    wall::{Blocking, Wall, closest_on_segment},
};

use crate::{
    doors,
    editor::SceneEditor,
    ports::IdGenerator,
    snap::{SnapMode, snap_point_on},
};

/// Vertices closer than this are the same point.
const SAME: f64 = 1e-6;

/// Where a wall point snapped to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WallSnap {
    /// An existing wall vertex.
    Vertex(Point),
    /// A point on segment `segment` of `wall` (between two vertices).
    Segment {
        /// The point on the segment.
        point: Point,
        /// The wall.
        wall: WallId,
        /// Index of the segment (its first vertex).
        segment: usize,
    },
    /// The grid (or free, with snapping off).
    Grid(Point),
}

impl WallSnap {
    /// The snapped position.
    pub fn point(self) -> Point {
        match self {
            Self::Vertex(p) | Self::Grid(p) | Self::Segment { point: p, .. } => p,
        }
    }
}

fn distance(a: Point, b: Point) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

/// Snaps `p` for wall drawing: to the nearest wall vertex within `reach`,
/// else onto the nearest wall segment within `reach`, else to the grid.
/// Walls in `ignore` are skipped (e.g. the one being edited).
pub fn snap_wall_point(
    scene: &Scene,
    p: Point,
    reach: f64,
    mode: SnapMode,
    ignore: &[WallId],
) -> WallSnap {
    let walls = || scene.level_walls().filter(|w| !ignore.contains(&w.id));
    let vertex = walls()
        .flat_map(|w| w.points.iter().copied())
        .map(|v| (v, distance(v, p)))
        .filter(|(_, d)| *d <= reach)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((v, _)) = vertex {
        return WallSnap::Vertex(v);
    }
    let segment = walls()
        .flat_map(|w| {
            w.segments().enumerate().map(move |(i, (a, b))| {
                let (q, d) = closest_on_segment(p, a, b);
                (w.id, i, q, d)
            })
        })
        .filter(|(.., d)| *d <= reach)
        .min_by(|a, b| a.3.total_cmp(&b.3));
    if let Some((wall, segment, point, _)) = segment {
        return WallSnap::Segment {
            point,
            wall,
            segment,
        };
    }
    WallSnap::Grid(snap_point_on(scene.grid.kind, p, mode))
}

/// Adds a wall through `points` (each as snapped) as one undo step. Points
/// that landed on another wall's segment add a vertex there, so the walls
/// stay joined. Consecutive duplicate points are dropped.
pub fn add_wall(
    editor: &mut SceneEditor,
    ids: &mut dyn IdGenerator,
    points: &[WallSnap],
    blocks: Blocking,
) -> Result<WallId, CommandError> {
    let id = WallId(ids.next_id());
    let level = editor.scene().level.id;
    let mut path: Vec<Point> = Vec::new();
    for p in points.iter().map(|s| s.point()) {
        if path.last().is_none_or(|last| distance(*last, p) > SAME) {
            path.push(p);
        }
    }
    if path.len() < 2 {
        return Err(CommandError::DegenerateWall(id));
    }
    let mut commands: Vec<Box<dyn Command>> = Vec::new();
    // Split segments of other walls where the new wall touches them.
    let mut changed: Vec<Wall> = Vec::new();
    for snap in points {
        if let WallSnap::Segment { point, wall, .. } = *snap {
            let current = changed
                .iter()
                .find(|w| w.id == wall)
                .cloned()
                .or_else(|| editor.scene().wall(wall).cloned());
            if let Some(mut w) = current {
                insert_vertex(&mut w, point);
                changed.retain(|c| c.id != wall);
                changed.push(w);
            }
        }
    }
    // Split walls first, then move their doors onto the new segments.
    let scene = editor.scene();
    let mut moved_doors: Vec<Box<dyn Command>> = Vec::new();
    for wall in &changed {
        if let Some(old) = scene.wall(wall.id) {
            moved_doors.extend(
                doors::reattach(old, wall, &scene.doors)
                    .into_iter()
                    .map(|door| Box::new(SetDoorCommand { door }) as Box<dyn Command>),
            );
        }
    }
    commands.extend(
        changed
            .into_iter()
            .map(|wall| Box::new(SetWallCommand { wall }) as Box<dyn Command>),
    );
    commands.extend(moved_doors);
    commands.push(Box::new(AddWallCommand {
        wall: Wall {
            id,
            points: path,
            blocks,
            levels: vec![level],
            style: None,
            opaque: Opaque::default(),
        },
        at: None,
    }));
    editor.execute(&CompositeCommand {
        label: "add wall",
        commands,
    })?;
    Ok(id)
}

/// Inserts `p` as a vertex on the segment of `wall` closest to it (no-op
/// if it's already a vertex).
fn insert_vertex(wall: &mut Wall, p: Point) {
    if wall.points.iter().any(|v| distance(*v, p) <= SAME) {
        return;
    }
    let best = wall
        .segments()
        .enumerate()
        .map(|(i, (a, b))| (i, closest_on_segment(p, a, b).1))
        .min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((i, _)) = best {
        wall.points.insert(i + 1, p);
    }
}

/// The wall whose segment is nearest to `p`, within `reach`.
pub fn wall_at(scene: &Scene, p: Point, reach: f64) -> Option<WallId> {
    scene
        .level_walls()
        .flat_map(|w| {
            w.segments()
                .map(move |(a, b)| (w.id, closest_on_segment(p, a, b).1))
        })
        .filter(|(_, d)| *d <= reach)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(id, _)| id)
}

/// Index of `wall`'s vertex nearest to `p`, within `reach`.
pub fn vertex_at(scene: &Scene, wall: WallId, p: Point, reach: f64) -> Option<usize> {
    scene
        .wall(wall)?
        .points
        .iter()
        .enumerate()
        .map(|(i, v)| (i, distance(*v, p)))
        .filter(|(_, d)| *d <= reach)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// Moves every wall vertex at `from` to `to`, so joined walls stay joined.
/// One step (within a transaction: part of it).
pub fn move_vertex(editor: &mut SceneEditor, from: Point, to: Point) -> Result<(), CommandError> {
    let commands: Vec<Box<dyn Command>> = editor
        .scene()
        .level_walls()
        .filter(|w| w.points.iter().any(|v| distance(*v, from) <= SAME))
        .map(|w| {
            let mut wall = w.clone();
            for v in &mut wall.points {
                if distance(*v, from) <= SAME {
                    *v = to;
                }
            }
            Box::new(SetWallCommand { wall }) as Box<dyn Command>
        })
        .collect();
    if commands.is_empty() {
        return Ok(());
    }
    editor.execute(&CompositeCommand {
        label: "move wall point",
        commands,
    })
}

/// Where a wall-mounted object of `size` near `center` hangs on the nearest
/// wall within `reach`: its position (back edge flush with the wall, on the
/// side of `center`) and rotation in degrees. The back of an asset is its
/// top edge at rotation 0.
pub fn hang_on_wall(scene: &Scene, center: Point, size: Point, reach: f64) -> Option<(Point, f64)> {
    let (q, a, b) = scene
        .level_walls()
        .flat_map(|w| w.segments())
        .map(|(a, b)| (closest_on_segment(center, a, b), a, b))
        .filter(|((_, d), ..)| *d <= reach)
        .min_by(|x, y| x.0.1.total_cmp(&y.0.1))
        .map(|((q, _), a, b)| (q, a, b))?;
    // Unit normal from the wall towards the object.
    let (mut nx, mut ny) = (center.x - q.x, center.y - q.y);
    let len = nx.hypot(ny);
    if len < 1e-9 {
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let l = dx.hypot(dy).max(1e-9);
        (nx, ny) = (-dy / l, dx / l);
    } else {
        (nx, ny) = (nx / len, ny / len);
    }
    let half = size.y / 2.0;
    let position = Point::new(q.x + nx * half, q.y + ny * half);
    // Rotating the local "up" (0, -1) clockwise by r gives (sin r, -cos r);
    // it must point at the wall, i.e. along -n.
    let rotation = (-nx).atan2(ny).to_degrees().rem_euclid(360.0);
    Some((position, rotation))
}

/// Changes what wall `id` blocks.
pub fn set_blocking(
    editor: &mut SceneEditor,
    id: WallId,
    blocks: Blocking,
) -> Result<(), CommandError> {
    let mut wall = editor
        .scene()
        .wall(id)
        .cloned()
        .ok_or(CommandError::UnknownWall(id))?;
    if wall.blocks == blocks {
        return Ok(());
    }
    wall.blocks = blocks;
    editor.execute(&SetWallCommand { wall })
}

/// Removes wall `id` and its doors (one undo step).
pub fn remove_wall(editor: &mut SceneEditor, id: WallId) -> Result<(), CommandError> {
    let mut commands: Vec<Box<dyn Command>> = editor
        .scene()
        .doors
        .iter()
        .filter(|d| d.wall == id)
        .rev()
        .map(|d| Box::new(RemoveDoorCommand { id: d.id }) as Box<dyn Command>)
        .collect();
    commands.push(Box::new(RemoveWallCommand { id }));
    editor.execute(&CompositeCommand {
        label: "remove wall",
        commands,
    })
}

/// Gives wall `id` new `points`; its doors move along to the nearest
/// segment, and doors that no longer fit are removed. One undo step.
pub fn reshape_wall(
    editor: &mut SceneEditor,
    id: WallId,
    points: Vec<Point>,
) -> Result<(), CommandError> {
    let scene = editor.scene();
    let old = scene.wall(id).ok_or(CommandError::UnknownWall(id))?;
    let mut wall = old.clone();
    wall.points = points;
    let moved = doors::reattach(old, &wall, &scene.doors);
    let mut commands: Vec<Box<dyn Command>> = vec![Box::new(SetWallCommand { wall })];
    for door in scene.doors.iter().filter(|d| d.wall == id) {
        match moved.iter().find(|m| m.id == door.id) {
            Some(m) => commands.push(Box::new(SetDoorCommand { door: m.clone() })),
            None => commands.push(Box::new(RemoveDoorCommand { id: door.id })),
        }
    }
    editor.execute(&CompositeCommand {
        label: "edit wall",
        commands,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        document::{Document, new_scene},
        ports::SequentialIdGenerator,
    };

    fn grid(x: f64, y: f64) -> WallSnap {
        WallSnap::Grid(Point::new(x, y))
    }

    fn setup() -> (Document, SequentialIdGenerator, WallId) {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let id = add_wall(
            doc.editor_mut(),
            &mut ids,
            &[grid(0.0, 0.0), grid(4.0, 0.0), grid(4.0, 4.0)],
            Blocking::WALL,
        )
        .unwrap();
        (doc, ids, id)
    }

    #[test]
    fn points_snap_to_vertices_then_segments_then_grid() {
        let (doc, _, wall) = setup();
        let s = doc.scene();
        let snap = |x, y| snap_wall_point(s, Point::new(x, y), 0.3, SnapMode::Cells, &[]);
        assert_eq!(snap(4.2, 0.1), WallSnap::Vertex(Point::new(4.0, 0.0)));
        assert_eq!(
            snap(2.3, 0.2),
            WallSnap::Segment {
                point: Point::new(2.3, 0.0),
                wall,
                segment: 0
            }
        );
        assert_eq!(snap(2.3, 2.2), WallSnap::Grid(Point::new(2.0, 2.0)));
        assert_eq!(
            snap_wall_point(s, Point::new(4.2, 0.1), 0.3, SnapMode::Off, &[wall]),
            WallSnap::Grid(Point::new(4.2, 0.1)),
            "ignored walls don't attract"
        );
    }

    #[test]
    fn a_wall_starting_on_a_segment_splits_it_in_one_step() {
        let (mut doc, mut ids, first) = setup();
        let on_segment = WallSnap::Segment {
            point: Point::new(2.0, 0.0),
            wall: first,
            segment: 0,
        };
        let second = add_wall(
            doc.editor_mut(),
            &mut ids,
            &[on_segment, grid(2.0, 3.0)],
            Blocking::WALL,
        )
        .unwrap();
        assert_eq!(doc.scene().wall(first).unwrap().points.len(), 4);
        assert_eq!(
            doc.scene().wall(second).unwrap().points[0],
            Point::new(2.0, 0.0)
        );

        doc.editor_mut().undo().unwrap();
        assert_eq!(
            doc.scene().wall(first).unwrap().points.len(),
            3,
            "split undone too"
        );
        assert!(doc.scene().wall(second).is_none());
    }

    #[test]
    fn joined_vertices_move_together() {
        let (mut doc, mut ids, first) = setup();
        let corner = WallSnap::Vertex(Point::new(4.0, 4.0));
        let second = add_wall(
            doc.editor_mut(),
            &mut ids,
            &[corner, grid(0.0, 4.0)],
            Blocking::WALL,
        )
        .unwrap();
        move_vertex(doc.editor_mut(), Point::new(4.0, 4.0), Point::new(5.0, 5.0)).unwrap();
        assert_eq!(
            doc.scene().wall(first).unwrap().points[2],
            Point::new(5.0, 5.0)
        );
        assert_eq!(
            doc.scene().wall(second).unwrap().points[0],
            Point::new(5.0, 5.0)
        );
    }

    #[test]
    fn hit_testing_and_blocking_edits() {
        let (mut doc, _, wall) = setup();
        assert_eq!(wall_at(doc.scene(), Point::new(4.1, 2.0), 0.2), Some(wall));
        assert_eq!(wall_at(doc.scene(), Point::new(2.0, 2.0), 0.2), None);
        assert_eq!(
            vertex_at(doc.scene(), wall, Point::new(3.9, 0.1), 0.2),
            Some(1)
        );
        set_blocking(doc.editor_mut(), wall, Blocking::TERRAIN).unwrap();
        assert_eq!(doc.scene().wall(wall).unwrap().blocks, Blocking::TERRAIN);
        remove_wall(doc.editor_mut(), wall).unwrap();
        assert!(doc.scene().walls.is_empty());
    }

    #[test]
    fn wall_mounted_objects_hang_flush_facing_away() {
        let (doc, _, _) = setup();
        let size = Point::new(1.0, 0.5);
        // Below the top wall (y = 0): unrotated, back edge on the wall.
        let (p, r) = hang_on_wall(doc.scene(), Point::new(2.0, 0.6), size, 1.0).unwrap();
        assert!(
            (p.x - 2.0).abs() < 1e-9 && (p.y - 0.25).abs() < 1e-9,
            "{p:?}"
        );
        assert!(r.abs() < 1e-9 || (r - 360.0).abs() < 1e-9);
        // Above it: upside down.
        let (p, r) = hang_on_wall(doc.scene(), Point::new(2.0, -0.6), size, 1.0).unwrap();
        assert!((p.y + 0.25).abs() < 1e-9);
        assert!((r - 180.0).abs() < 1e-9);
        // Left of the right wall (x = 4): back faces +x, i.e. rotated 90°.
        let (p, r) = hang_on_wall(doc.scene(), Point::new(3.5, 2.0), size, 1.0).unwrap();
        assert!((p.x - 3.75).abs() < 1e-9);
        assert!((r - 90.0).abs() < 1e-9, "{r}");
        assert!(hang_on_wall(doc.scene(), Point::new(2.0, 2.0), size, 1.0).is_none());
    }

    #[test]
    fn a_wall_needs_two_distinct_points() {
        let (mut doc, mut ids, _) = setup();
        let err = add_wall(
            doc.editor_mut(),
            &mut ids,
            &[grid(1.0, 1.0), grid(1.0, 1.0)],
            Blocking::WALL,
        );
        assert!(matches!(err, Err(CommandError::DegenerateWall(_))));
    }
}
