//! Use case: doors and windows on wall segments (Door tool, Select tool).

use mapsloth_domain::{
    command::{AddDoorCommand, CommandError, RemoveDoorCommand, SetDoorCommand},
    door::{Door, DoorKind, DoorState},
    geometry::Point,
    id::DoorId,
    opaque::Opaque,
    scene::Scene,
    wall::{Wall, closest_on_segment},
};

use crate::{editor::SceneEditor, ports::IdGenerator};

/// Default door width in grid units.
pub const DOOR_WIDTH: f64 = 1.0;

fn length(a: Point, b: Point) -> f64 {
    (b.x - a.x).hypot(b.y - a.y)
}

/// Position of `p` along segment `a`–`b` as a fraction (clamped to 0..=1).
fn fraction(p: Point, a: Point, b: Point) -> f64 {
    let len2 = (b.x - a.x).powi(2) + (b.y - a.y).powi(2);
    if len2 == 0.0 {
        return 0.0;
    }
    (((p.x - a.x) * (b.x - a.x) + (p.y - a.y) * (b.y - a.y)) / len2).clamp(0.0, 1.0)
}

/// The wall segment nearest to `p` within `reach`: wall, segment index.
fn segment_at(scene: &Scene, p: Point, reach: f64) -> Option<(&Wall, usize)> {
    scene
        .walls
        .iter()
        .flat_map(|w| {
            w.segments()
                .enumerate()
                .map(move |(i, (a, b))| (w, i, closest_on_segment(p, a, b).1))
        })
        .filter(|(.., d)| *d <= reach)
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(w, i, _)| (w, i))
}

/// The span of a door `width` wide centered at `p` on segment `a`–`b`,
/// shifted to stay within the segment (the whole segment if it's shorter).
fn span_at(p: Point, a: Point, b: Point, width: f64) -> (f64, f64) {
    let len = length(a, b);
    if len <= width {
        return (0.0, 1.0);
    }
    let half = width / len / 2.0;
    let center = fraction(p, a, b).clamp(half, 1.0 - half);
    (center - half, center + half)
}

/// Places a door of `kind`, `width` wide, centered at `p` on the nearest
/// wall segment within `reach`. One undo step.
pub fn place_door(
    editor: &mut SceneEditor,
    ids: &mut dyn IdGenerator,
    p: Point,
    reach: f64,
    width: f64,
    kind: DoorKind,
) -> Result<Option<DoorId>, CommandError> {
    let Some((wall, segment)) = segment_at(editor.scene(), p, reach) else {
        return Ok(None);
    };
    let (a, b) = (wall.points[segment], wall.points[segment + 1]);
    let id = DoorId(ids.next_id());
    let door = Door {
        id,
        wall: wall.id,
        segment,
        span: span_at(p, a, b, width),
        kind,
        state: DoorState::Closed,
        opaque: Opaque::default(),
    };
    editor.execute(&AddDoorCommand { door, at: None })?;
    Ok(Some(id))
}

/// The door nearest to `p` within `reach`.
pub fn door_at(scene: &Scene, p: Point, reach: f64) -> Option<DoorId> {
    scene
        .doors
        .iter()
        .filter_map(|d| {
            let (a, b) = d.endpoints(scene.wall(d.wall)?)?;
            Some((d.id, closest_on_segment(p, a, b).1))
        })
        .filter(|(_, d)| *d <= reach)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(id, _)| id)
}

/// Changes door `id` with `change` (one undo step).
pub fn edit_door(
    editor: &mut SceneEditor,
    id: DoorId,
    change: impl FnOnce(&mut Door),
) -> Result<(), CommandError> {
    let mut door = editor
        .scene()
        .door(id)
        .cloned()
        .ok_or(CommandError::UnknownDoor(id))?;
    change(&mut door);
    editor.execute(&SetDoorCommand { door })
}

/// Removes door `id` (one undo step).
pub fn remove_door(editor: &mut SceneEditor, id: DoorId) -> Result<(), CommandError> {
    editor.execute(&RemoveDoorCommand { id })
}

/// `doors` of `old` moved onto the matching segments of `new` (the same
/// wall after vertices were inserted), keeping their place in the world.
pub fn reattach(old: &Wall, new: &Wall, doors: &[Door]) -> Vec<Door> {
    doors
        .iter()
        .filter(|d| d.wall == old.id)
        .filter_map(|d| {
            let (start, end) = d.endpoints(old)?;
            let mid = Point::new((start.x + end.x) / 2.0, (start.y + end.y) / 2.0);
            let (segment, _) = new
                .segments()
                .enumerate()
                .map(|(i, (a, b))| (i, closest_on_segment(mid, a, b).1))
                .min_by(|a, b| a.1.total_cmp(&b.1))?;
            let (a, b) = (new.points[segment], new.points[segment + 1]);
            let (s, e) = (fraction(start, a, b), fraction(end, a, b));
            let mut moved = d.clone();
            moved.segment = segment;
            moved.span = if s < e { (s, e) } else { (0.0, 1.0) };
            Some(moved)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use mapsloth_domain::wall::Blocking;

    use super::*;
    use crate::{
        document::{Document, new_scene},
        ports::SequentialIdGenerator,
        walls::{self, WallSnap},
    };

    fn setup() -> (Document, SequentialIdGenerator) {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let points =
            [(0.0, 0.0), (8.0, 0.0), (8.0, 2.0)].map(|(x, y)| WallSnap::Grid(Point::new(x, y)));
        walls::add_wall(doc.editor_mut(), &mut ids, &points, Blocking::WALL).unwrap();
        (doc, ids)
    }

    #[test]
    fn doors_are_centered_on_the_click_and_stay_on_the_segment() {
        let (mut doc, mut ids) = setup();
        let id = place_door(
            doc.editor_mut(),
            &mut ids,
            Point::new(4.0, 0.1),
            0.3,
            1.0,
            DoorKind::Door,
        )
        .unwrap()
        .unwrap();
        assert_eq!(doc.scene().door(id).unwrap().span, (0.4375, 0.5625));
        let edge = place_door(
            doc.editor_mut(),
            &mut ids,
            Point::new(0.1, 0.0),
            0.3,
            1.0,
            DoorKind::Window,
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            doc.scene().door(edge).unwrap().span,
            (0.0, 0.125),
            "shifted inside"
        );
        let short = place_door(
            doc.editor_mut(),
            &mut ids,
            Point::new(8.0, 1.0),
            0.3,
            3.0,
            DoorKind::Door,
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            doc.scene().door(short).unwrap().span,
            (0.0, 1.0),
            "fills a short segment"
        );
        assert_eq!(
            place_door(
                doc.editor_mut(),
                &mut ids,
                Point::new(4.0, 5.0),
                0.3,
                1.0,
                DoorKind::Door
            )
            .unwrap(),
            None,
            "no wall nearby"
        );
        assert_eq!(door_at(doc.scene(), Point::new(4.2, 0.1), 0.3), Some(id));
    }

    #[test]
    fn splitting_a_wall_keeps_its_doors_in_place() {
        let (mut doc, mut ids) = setup();
        let door = place_door(
            doc.editor_mut(),
            &mut ids,
            Point::new(6.0, 0.0),
            0.3,
            1.0,
            DoorKind::Door,
        )
        .unwrap()
        .unwrap();
        let wall = doc.scene().walls[0].id;
        let before = doc
            .scene()
            .door(door)
            .unwrap()
            .endpoints(doc.scene().wall(wall).unwrap());
        // A new wall starting on the first segment at x = 2 inserts a vertex before the door.
        let split = WallSnap::Segment {
            point: Point::new(2.0, 0.0),
            wall,
            segment: 0,
        };
        walls::add_wall(
            doc.editor_mut(),
            &mut ids,
            &[split, WallSnap::Grid(Point::new(2.0, 4.0))],
            Blocking::WALL,
        )
        .unwrap();
        let moved = doc.scene().door(door).unwrap();
        assert_eq!(moved.segment, 1);
        let after = moved.endpoints(doc.scene().wall(wall).unwrap());
        assert_eq!(after, before, "same place in the world");
    }

    #[test]
    fn removing_a_wall_removes_its_doors_and_undo_restores_both() {
        let (mut doc, mut ids) = setup();
        place_door(
            doc.editor_mut(),
            &mut ids,
            Point::new(4.0, 0.0),
            0.3,
            1.0,
            DoorKind::Door,
        )
        .unwrap();
        let wall = doc.scene().walls[0].id;
        walls::remove_wall(doc.editor_mut(), wall).unwrap();
        assert!(doc.scene().doors.is_empty());
        doc.editor_mut().undo().unwrap();
        assert_eq!(doc.scene().doors.len(), 1);
        assert_eq!(doc.scene().walls.len(), 1);
    }

    #[test]
    fn toggling_and_retyping() {
        let (mut doc, mut ids) = setup();
        let id = place_door(
            doc.editor_mut(),
            &mut ids,
            Point::new(4.0, 0.0),
            0.3,
            1.0,
            DoorKind::Door,
        )
        .unwrap()
        .unwrap();
        edit_door(doc.editor_mut(), id, |d| d.state = d.state.toggled()).unwrap();
        edit_door(doc.editor_mut(), id, |d| d.kind = DoorKind::Secret).unwrap();
        let d = doc.scene().door(id).unwrap();
        assert_eq!((d.state, d.kind), (DoorState::Open, DoorKind::Secret));
        remove_door(doc.editor_mut(), id).unwrap();
        assert!(doc.scene().doors.is_empty());
    }
}
