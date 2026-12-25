//! Use case: doors and windows on wall segments (Door tool, Select tool).

use mapsloth_domain::{
    command::{AddDoorCommand, CommandError, RemoveDoorCommand, SetDoorCommand},
    door::{Door, DoorAnimation, DoorKind, DoorSound, DoorState},
    geometry::Point,
    id::{DoorId, LevelId},
    opaque::Opaque,
    scene::{ContentHash, Scene},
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

/// How far (grid units) a door may lie off a wall's line and still open it.
const ON_LINE: f64 = 1e-3;

/// An opening in a wall segment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gap<'a> {
    /// Fractions along the segment, start before end.
    pub span: (f64, f64),
    /// The door making it.
    pub door: &'a Door,
    /// Whether the door belongs to this wall (`false`: to another wall
    /// lying on this one, e.g. the other room's copy of a shared wall).
    pub own: bool,
}

/// The openings doors make in segment `segment` of `wall`, by start: its
/// own doors, and doors of other walls lying on it that are on all of its
/// levels. Without the latter, a doubled wall would block an open door.
pub fn gaps<'a>(scene: &'a Scene, wall: &Wall, segment: usize) -> Vec<Gap<'a>> {
    let (Some(&a), Some(&b)) = (wall.points.get(segment), wall.points.get(segment + 1)) else {
        return Vec::new();
    };
    let length = (b.x - a.x).hypot(b.y - a.y);
    if length < 1e-9 {
        return Vec::new();
    }
    let off_line =
        |p: Point| ((b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x)).abs() / length;
    let along =
        |p: Point| ((p.x - a.x) * (b.x - a.x) + (p.y - a.y) * (b.y - a.y)) / (length * length);
    let mut out: Vec<Gap> = scene
        .doors
        .iter()
        .filter_map(|door| {
            if door.wall == wall.id {
                return (door.segment == segment).then_some(Gap {
                    span: door.span,
                    door,
                    own: true,
                });
            }
            let other = scene.wall(door.wall)?;
            if !covers(&other.levels, &wall.levels) {
                return None;
            }
            let (p, q) = door.endpoints(other)?;
            if off_line(p) > ON_LINE || off_line(q) > ON_LINE {
                return None;
            }
            let (s, e) = (along(p), along(q));
            let span = (s.min(e).max(0.0), s.max(e).min(1.0));
            (span.1 - span.0 > 1e-9).then_some(Gap {
                span,
                door,
                own: false,
            })
        })
        .collect();
    out.sort_by(|x, y| x.span.0.total_cmp(&y.span.0));
    out
}

/// Whether level set `outer` includes every level of `inner` (empty = all).
fn covers(outer: &[LevelId], inner: &[LevelId]) -> bool {
    outer.is_empty() || (!inner.is_empty() && inner.iter().all(|l| outer.contains(l)))
}

/// The wall segment nearest to `p` within `reach`: wall, segment index.
fn segment_at(scene: &Scene, p: Point, reach: f64) -> Option<(&Wall, usize)> {
    scene
        .level_walls()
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

/// How a new door looks: its image and how it opens (ADR-0066).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DoorLook {
    /// The image drawn in the gap.
    pub art: Option<ContentHash>,
    /// How the image opens in VTTs that animate doors.
    pub animation: DoorAnimation,
    /// The sound it makes in VTTs that play one (ADR-0081).
    pub sound: Option<DoorSound>,
}

/// Places a door of `kind`, `width` wide, centered at `p` on the nearest
/// wall segment within `reach`, looking like `look`. One undo step.
pub fn place_door(
    editor: &mut SceneEditor,
    ids: &mut dyn IdGenerator,
    p: Point,
    reach: f64,
    width: f64,
    kind: DoorKind,
    look: DoorLook,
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
        art: look.art,
        animation: look.animation,
        sound: look.sound,
        opaque: Opaque::default(),
    };
    editor.execute(&AddDoorCommand { door, at: None })?;
    Ok(Some(id))
}

/// Breaks a breach into the wall segment nearest to `from` within `reach`
/// (ADR-0070): a broken opening without an image, from `from` to `to`
/// along the segment, or `width` wide around `from` if `to` is `None` (or
/// too close). One undo step.
pub fn breach(
    editor: &mut SceneEditor,
    ids: &mut dyn IdGenerator,
    from: Point,
    to: Option<Point>,
    reach: f64,
    width: f64,
) -> Result<Option<DoorId>, CommandError> {
    let Some((wall, segment)) = segment_at(editor.scene(), from, reach) else {
        return Ok(None);
    };
    let (a, b) = (wall.points[segment], wall.points[segment + 1]);
    let len = length(a, b);
    let span = match to {
        Some(to) => {
            let (s, e) = (
                fraction(from, a, b).clamp(0.0, 1.0),
                fraction(to, a, b).clamp(0.0, 1.0),
            );
            if (e - s).abs() * len >= MIN_DOOR_WIDTH {
                (s.min(e), s.max(e))
            } else {
                span_at(from, a, b, width)
            }
        }
        None => span_at(from, a, b, width),
    };
    let id = DoorId(ids.next_id());
    let door = Door {
        id,
        wall: wall.id,
        segment,
        span,
        kind: DoorKind::Door,
        state: DoorState::Broken,
        art: None,
        animation: DoorAnimation::default(),
        sound: None,
        opaque: Opaque::default(),
    };
    editor.execute(&AddDoorCommand { door, at: None })?;
    Ok(Some(id))
}

/// Breaks door or window `id` (ADR-0070): it stays open for good, its
/// image shattered. One undo step.
pub fn break_door(editor: &mut SceneEditor, id: DoorId) -> Result<(), CommandError> {
    edit_door(editor, id, |d| d.state = DoorState::Broken)
}

/// The door nearest to `p` within `reach`.
pub fn door_at(scene: &Scene, p: Point, reach: f64) -> Option<DoorId> {
    scene
        .level_doors()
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

/// Narrowest a door can be dragged, in grid units.
pub const MIN_DOOR_WIDTH: f64 = 0.25;

/// Moves one end of door `id` (`end` 0 = start, 1 = end) to where `to`
/// projects onto its wall segment, keeping it at least
/// [`MIN_DOOR_WIDTH`] wide, on the segment and clear of other doors there.
pub fn move_door_end(
    editor: &mut SceneEditor,
    id: DoorId,
    end: usize,
    to: Point,
) -> Result<(), CommandError> {
    let scene = editor.scene();
    let door = scene.door(id).ok_or(CommandError::UnknownDoor(id))?;
    let wall = scene
        .wall(door.wall)
        .ok_or(CommandError::UnknownWall(door.wall))?;
    let (Some(&a), Some(&b)) = (
        wall.points.get(door.segment),
        wall.points.get(door.segment + 1),
    ) else {
        return Err(CommandError::UnknownWall(door.wall));
    };
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len = dx.hypot(dy);
    if len <= MIN_DOOR_WIDTH {
        return Ok(());
    }
    let t = ((to.x - a.x) * dx + (to.y - a.y) * dy) / (len * len);
    let min = MIN_DOOR_WIDTH / len;
    // Neighbouring doors on the same segment bound how far it can go.
    let others = scene
        .doors
        .iter()
        .filter(|d| d.id != id && d.wall == door.wall && d.segment == door.segment);
    let (start, finish) = door.span;
    let span = if end == 0 {
        let floor = others
            .map(|d| d.span.1)
            .filter(|e| *e <= start + 1e-9)
            .fold(0.0, f64::max);
        (t.clamp(floor, finish - min), finish)
    } else {
        let ceiling = others
            .map(|d| d.span.0)
            .filter(|s| *s >= finish - 1e-9)
            .fold(1.0, f64::min);
        (start, t.clamp(start + min, ceiling))
    };
    if span == door.span {
        return Ok(());
    }
    edit_door(editor, id, |d| d.span = span)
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

/// Makes door `id` `width` grid units wide around its middle, within its
/// wall segment (at least [`MIN_DOOR_WIDTH`]). One undo step.
pub fn resize_door(editor: &mut SceneEditor, id: DoorId, width: f64) -> Result<(), CommandError> {
    let scene = editor.scene();
    let mut door = scene
        .door(id)
        .cloned()
        .ok_or(CommandError::UnknownDoor(id))?;
    let wall = scene
        .wall(door.wall)
        .ok_or(CommandError::UnknownWall(door.wall))?;
    let (Some(&a), Some(&b)) = (
        wall.points.get(door.segment),
        wall.points.get(door.segment + 1),
    ) else {
        return Err(CommandError::DoorOffWall(id));
    };
    let length = (b.x - a.x).hypot(b.y - a.y).max(1e-9);
    let half = (width.max(MIN_DOOR_WIDTH) / length / 2.0).min(0.5);
    let middle = ((door.span.0 + door.span.1) / 2.0).clamp(half, 1.0 - half);
    door.span = (middle - half, middle + half);
    editor.execute(&SetDoorCommand { door })
}

#[cfg(test)]
mod tests {
    use mapsloth_domain::{command::AddWallCommand, id::WallId, wall::Blocking};

    use super::*;
    use crate::{
        document::{Document, new_scene},
        lights,
        ports::{IdGenerator, SequentialIdGenerator},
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
    fn door_ends_drag_along_the_wall_within_limits() {
        let (mut doc, mut ids) = setup();
        let place = |doc: &mut Document, ids: &mut SequentialIdGenerator, x: f64| {
            place_door(
                doc.editor_mut(),
                ids,
                Point::new(x, 0.0),
                0.3,
                1.0,
                DoorKind::Door,
                DoorLook::default(),
            )
            .unwrap()
            .unwrap()
        };
        let door = place(&mut doc, &mut ids, 4.0);
        let neighbour = place(&mut doc, &mut ids, 6.5);
        let span = |doc: &Document| doc.scene().door(door).unwrap().span;
        // Wider to the left (the cursor may be off the wall).
        move_door_end(doc.editor_mut(), door, 0, Point::new(3.0, 0.4)).unwrap();
        assert_eq!(span(&doc), (0.375, 0.5625));
        // Not past the neighbour, not narrower than a quarter cell.
        move_door_end(doc.editor_mut(), door, 1, Point::new(9.0, 0.0)).unwrap();
        assert_eq!(span(&doc).1, doc.scene().door(neighbour).unwrap().span.0);
        move_door_end(doc.editor_mut(), door, 1, Point::new(0.0, 0.0)).unwrap();
        assert_eq!(span(&doc), (0.375, 0.375 + 0.25 / 8.0));
        move_door_end(doc.editor_mut(), door, 0, Point::new(-5.0, 0.0)).unwrap();
        assert_eq!(span(&doc).0, 0.0, "not off the segment");
    }

    #[test]
    fn a_breach_is_a_broken_opening_dragged_or_clicked() {
        let (mut doc, mut ids) = setup();
        let dragged = breach(
            doc.editor_mut(),
            &mut ids,
            Point::new(5.0, 0.1),
            Some(Point::new(2.0, -0.2)),
            0.3,
            1.0,
        )
        .unwrap()
        .unwrap();
        let d = doc.scene().door(dragged).unwrap();
        assert_eq!(d.span, (0.25, 0.625), "from 2 to 5 along the wall");
        assert_eq!((d.state, d.art.clone()), (DoorState::Broken, None));
        let sight = lights::blockers(doc.scene(), lights::Sense::Sight);
        assert!(
            !sight
                .iter()
                .any(|(a, b)| a.y == 0.0 && b.y == 0.0 && a.x.min(b.x) < 4.0 && a.x.max(b.x) > 3.0),
            "sight passes: {sight:?}"
        );
        let clicked = breach(
            doc.editor_mut(),
            &mut ids,
            Point::new(8.0, 1.0),
            None,
            0.3,
            1.0,
        )
        .unwrap()
        .unwrap();
        assert_eq!(doc.scene().door(clicked).unwrap().span, (0.25, 0.75));
        assert!(
            breach(
                doc.editor_mut(),
                &mut ids,
                Point::new(4.0, 5.0),
                None,
                0.3,
                1.0
            )
            .unwrap()
            .is_none(),
            "no wall there"
        );
        // A broken door stays open; breaking is one step.
        assert_eq!(DoorState::Broken.toggled(), DoorState::Broken);
        assert!(doc.editor_mut().undo().unwrap());
        assert!(doc.scene().door(clicked).is_none());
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
            DoorLook::default(),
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
            DoorLook::default(),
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
            DoorLook::default(),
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
                DoorKind::Door,
                DoorLook::default()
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
            DoorLook::default(),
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
            DoorLook::default(),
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
            DoorLook::default(),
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

    #[test]
    fn a_door_is_resized_around_its_middle_within_its_segment() {
        let (mut doc, mut ids) = setup();
        let id = place_door(
            doc.editor_mut(),
            &mut ids,
            Point::new(4.0, 0.0),
            0.5,
            1.0,
            DoorKind::Door,
            DoorLook::default(),
        )
        .unwrap()
        .unwrap();
        resize_door(doc.editor_mut(), id, 2.0).unwrap();
        let door = doc.scene().door(id).unwrap();
        assert_eq!(door.span, (0.375, 0.625), "2 of 8 units around the middle");
        resize_door(doc.editor_mut(), id, 20.0).unwrap();
        assert_eq!(
            doc.scene().door(id).unwrap().span,
            (0.0, 1.0),
            "at most the segment"
        );
        doc.editor_mut().undo().unwrap();
        assert_eq!(doc.scene().door(id).unwrap().span, (0.375, 0.625));
    }

    #[test]
    fn reshaping_a_wall_keeps_its_doors_on_it() {
        let (mut doc, mut ids) = setup();
        let wall = doc.scene().walls[0].id;
        let id = place_door(
            doc.editor_mut(),
            &mut ids,
            Point::new(4.0, 0.0),
            0.5,
            1.0,
            DoorKind::Door,
            DoorLook::default(),
        )
        .unwrap()
        .unwrap();
        // The first segment now runs from (0, 0) to (16, 0): the door stays at x = 4.
        let points = vec![
            Point::new(0.0, 0.0),
            Point::new(16.0, 0.0),
            Point::new(16.0, 2.0),
        ];
        walls::reshape_wall(doc.editor_mut(), wall, points).unwrap();
        let scene = doc.scene();
        let (a, b) = scene
            .door(id)
            .unwrap()
            .endpoints(scene.wall(wall).unwrap())
            .unwrap();
        assert_eq!((a.x + b.x) / 2.0, 4.0);
        doc.editor_mut().undo().unwrap();
        assert_eq!(
            doc.scene().wall(wall).unwrap().points[1],
            Point::new(8.0, 0.0)
        );
    }

    /// `setup`'s wall plus a second wall lying on its first segment the
    /// other way round (the next room's copy of a shared wall).
    fn doubled() -> (Document, SequentialIdGenerator, DoorId) {
        let (mut doc, mut ids) = setup();
        let id = place_door(
            doc.editor_mut(),
            &mut ids,
            Point::new(4.0, 0.0),
            0.5,
            2.0,
            DoorKind::Door,
            DoorLook::default(),
        )
        .unwrap()
        .unwrap();
        let copy = Wall {
            id: WallId(ids.next_id()),
            points: vec![Point::new(8.0, 0.0), Point::new(0.0, 0.0)],
            blocks: Blocking::WALL,
            levels: doc.scene().walls[0].levels.clone(),
            style: None,
            thickness: None,
            shadow: false,
            one_way: None,
            proximity: None,
            opaque: Opaque::default(),
        };
        doc.editor_mut()
            .execute(&AddWallCommand {
                wall: copy,
                at: None,
            })
            .unwrap();
        (doc, ids, id)
    }

    #[test]
    fn a_door_opens_walls_lying_on_its_own() {
        let (doc, _, id) = doubled();
        let scene = doc.scene();
        let copy = scene.walls.last().unwrap();
        let found = gaps(scene, copy, 0);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].door.id, found[0].own), (id, false));
        assert_eq!(found[0].span, (0.375, 0.625), "x 3..5 on the reversed copy");
        let own = gaps(scene, &scene.walls[0], 0);
        assert!(own[0].own);
        assert!(gaps(scene, &scene.walls[0], 1).is_empty(), "other segment");
    }

    #[test]
    fn an_open_door_lets_light_through_a_doubled_wall() {
        let (mut doc, _, id) = doubled();
        edit_door(doc.editor_mut(), id, |d| d.state = DoorState::Open).unwrap();
        let blockers = lights::light_blockers(doc.scene());
        let through_door = blockers
            .iter()
            .any(|(a, b)| a.y == 0.0 && b.y == 0.0 && a.x.min(b.x) < 4.0 && a.x.max(b.x) > 4.0);
        assert!(!through_door, "{blockers:?}");
    }
}
