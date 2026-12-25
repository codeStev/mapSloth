//! Use case: checking walls and doors. Walls lying on top of other walls (a
//! common Dungeondraft leftover) keep a door they run over blocked although
//! it's open; they can be fixed. Doors narrower than a cell are only
//! pointed out: a medium token doesn't fit through them.

use mapsloth_domain::{
    command::{
        AddDoorCommand, AddWallCommand, CommandError, RemoveDoorCommand, RemoveWallCommand,
        SetWallCommand, SwitchLevelCommand,
    },
    door::{Door, DoorKind},
    geometry::Point,
    id::{DoorId, LevelId, WallId},
    scene::Scene,
    wall::Wall,
};

use crate::{editor::SceneEditor, ports::IdGenerator};

/// How far (grid units) a segment may be off another one's line and still
/// lie on it.
const ON_LINE: f64 = 0.02;
/// Overlaps shorter than this (grid units) are touching ends, not overlaps.
const MIN_OVERLAP: f64 = 0.05;

/// One wall lying on another one.
#[derive(Debug, Clone, PartialEq)]
pub struct Overlap {
    /// The wall that stays (the one with the door, if any).
    pub kept: WallId,
    /// The wall whose overlapping piece is redundant.
    pub cut: WallId,
    /// Segment of `cut` the overlap is on.
    pub segment: usize,
    /// Start and end of the overlap as fractions along that segment.
    pub span: (f64, f64),
    /// Where the overlap starts (for highlighting).
    pub from: Point,
    /// Where it ends.
    pub to: Point,
    /// It runs over a door (the door opens it too, see `doors::gaps`, but
    /// it is drawn and exported as a wall where it isn't).
    pub blocks_door: bool,
    /// Both walls have doors there: left for the user to sort out.
    pub ambiguous: bool,
}

fn lerp(a: Point, b: Point, t: f64) -> Point {
    Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}

/// Fraction along `a`–`b` of `p`'s projection (unclamped) and its distance
/// from the line.
fn project(p: Point, a: Point, b: Point) -> (f64, f64) {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len = dx.hypot(dy);
    let t = ((p.x - a.x) * dx + (p.y - a.y) * dy) / (len * len);
    let off = ((p.x - a.x) * dy - (p.y - a.y) * dx).abs() / len;
    (t, off)
}

/// Whether a door of `wall` on `segment` intersects the fraction range.
fn has_door(doors: &[Door], wall: WallId, segment: usize, (t0, t1): (f64, f64)) -> bool {
    doors.iter().any(|d| {
        d.wall == wall && d.segment == segment && d.span.0 < t1 - 1e-6 && d.span.1 > t0 + 1e-6
    })
}

/// Doors narrower than this (cells) are reported; a little below one cell
/// so doors drawn by hand at about a cell don't count.
const NARROW: f64 = 0.95;

/// A door a medium (one-cell) token doesn't fit through.
#[derive(Debug, Clone, PartialEq)]
pub struct NarrowDoor {
    /// The door.
    pub door: DoorId,
    /// Its ends.
    pub from: Point,
    /// Its other end.
    pub to: Point,
    /// Its width in cells.
    pub width: f64,
}

/// Doors (not windows) on the current level narrower than a cell.
pub fn narrow_doors(scene: &Scene) -> Vec<NarrowDoor> {
    scene
        .level_doors()
        .filter(|d| d.kind != DoorKind::Window)
        .filter_map(|d| {
            let (from, to) = d.endpoints(scene.wall(d.wall)?)?;
            let width = to.distance(from);
            (width < NARROW).then_some(NarrowDoor {
                door: d.id,
                from,
                to,
                width,
            })
        })
        .collect()
}

/// Overlaps of walls on the current level, in wall order.
pub fn overlaps(scene: &Scene) -> Vec<Overlap> {
    let walls: Vec<&Wall> = scene.level_walls().collect();
    let mut out = Vec::new();
    for (ai, a) in walls.iter().enumerate() {
        for b in &walls[ai + 1..] {
            for (i, (a0, a1)) in a.segments().enumerate() {
                let len_a = a1.distance(a0);
                if len_a < MIN_OVERLAP {
                    continue;
                }
                for (j, (b0, b1)) in b.segments().enumerate() {
                    let (u0, d0) = project(b0, a0, a1);
                    let (u1, d1) = project(b1, a0, a1);
                    if d0 > ON_LINE || d1 > ON_LINE {
                        continue;
                    }
                    let (lo, hi) = (u0.min(u1).max(0.0), u0.max(u1).min(1.0));
                    if (hi - lo) * len_a < MIN_OVERLAP {
                        continue;
                    }
                    let (from, to) = (lerp(a0, a1, lo), lerp(a0, a1, hi));
                    // The same stretch as fractions along b's segment.
                    let tb = |p: Point| project(p, b0, b1).0.clamp(0.0, 1.0);
                    let (s0, s1) = (tb(from), tb(to));
                    let span_b = (s0.min(s1), s0.max(s1));
                    let door_a = has_door(&scene.doors, a.id, i, (lo, hi));
                    let door_b = has_door(&scene.doors, b.id, j, span_b);
                    let overlap = if door_b && !door_a {
                        Overlap {
                            kept: b.id,
                            cut: a.id,
                            segment: i,
                            span: (lo, hi),
                            from,
                            to,
                            blocks_door: true,
                            ambiguous: false,
                        }
                    } else {
                        Overlap {
                            kept: a.id,
                            cut: b.id,
                            segment: j,
                            span: span_b,
                            from,
                            to,
                            blocks_door: door_a,
                            ambiguous: door_a && door_b,
                        }
                    };
                    out.push(overlap);
                }
            }
        }
    }
    out
}

/// Cuts the overlapping piece out of `o.cut`: the wall keeps the part
/// before it, the part after becomes a new wall; doors move along.
fn cut(
    editor: &mut SceneEditor,
    ids: &mut dyn IdGenerator,
    o: &Overlap,
) -> Result<(), CommandError> {
    let scene = editor.scene();
    let wall = scene
        .wall(o.cut)
        .cloned()
        .ok_or(CommandError::UnknownWall(o.cut))?;
    let doors: Vec<Door> = scene
        .doors
        .iter()
        .filter(|d| d.wall == wall.id)
        .cloned()
        .collect();
    let j = o.segment;
    let (t0, t1) = o.span;
    let (p, q) = (wall.points[j], wall.points[j + 1]);
    let seg_len = q.distance(p);
    let mut first: Vec<Point> = wall.points[..=j].to_vec();
    if t0 * seg_len >= MIN_OVERLAP {
        first.push(lerp(p, q, t0));
    }
    let mut second: Vec<Point> = Vec::new();
    if (1.0 - t1) * seg_len >= MIN_OVERLAP {
        second.push(lerp(p, q, t1));
    }
    second.extend_from_slice(&wall.points[j + 1..]);
    let first_ok = first.len() >= 2;
    let second_ok = second.len() >= 2;

    for d in &doors {
        editor.execute(&RemoveDoorCommand { id: d.id })?;
    }
    let second_id = WallId(ids.next_id());
    if first_ok {
        let mut w = wall.clone();
        w.points = first.clone();
        editor.execute(&SetWallCommand { wall: w })?;
    } else {
        editor.execute(&RemoveWallCommand { id: wall.id })?;
    }
    if second_ok {
        let mut w = wall.clone();
        w.id = second_id;
        w.points = second.clone();
        editor.execute(&AddWallCommand { wall: w, at: None })?;
    }
    // Doors move to the piece they are on; ones inside the cut go (there
    // are none: walls are only cut where they have no door).
    for d in doors {
        let mut door = d.clone();
        let placed = if d.segment < j {
            first_ok
        } else if d.segment > j {
            door.wall = second_id;
            door.segment = d.segment - j - usize::from(second.len() == wall.points.len() - j - 1);
            second_ok
        } else if d.span.1 <= t0 + 1e-9 && first_ok && first.len() > j + 1 {
            door.span = (d.span.0 / t0, d.span.1 / t0);
            true
        } else if d.span.0 >= t1 - 1e-9 && second_ok {
            door.wall = second_id;
            door.segment = 0;
            door.span = ((d.span.0 - t1) / (1.0 - t1), (d.span.1 - t1) / (1.0 - t1));
            true
        } else {
            false
        };
        if placed {
            editor.execute(&AddDoorCommand { door, at: None })?;
        }
    }
    Ok(())
}

/// Removes every redundant overlapping piece on the current level (one
/// undo step). Overlaps where both walls have a door are left alone.
/// Returns how many were fixed.
pub fn fix_overlaps(
    editor: &mut SceneEditor,
    ids: &mut dyn IdGenerator,
) -> Result<usize, CommandError> {
    editor.begin_transaction("fix overlapping walls");
    match cut_all(editor, ids) {
        Ok(fixed) => {
            editor.commit_transaction();
            Ok(fixed)
        }
        Err(e) => {
            editor.rollback_transaction()?;
            Err(e)
        }
    }
}

/// [`fix_overlaps`] on every level (one undo step); the current level
/// stays current. Returns how many were fixed.
pub fn fix_overlaps_on_every_level(
    editor: &mut SceneEditor,
    ids: &mut dyn IdGenerator,
) -> Result<usize, CommandError> {
    let current = editor.scene().level.id;
    let levels: Vec<LevelId> = editor.scene().levels().iter().map(|l| l.id).collect();
    editor.begin_transaction("fix overlapping walls");
    let mut fixed = 0;
    let result = (|| {
        for id in levels {
            if editor.scene().level.id != id {
                editor.execute(&SwitchLevelCommand { to: id })?;
            }
            fixed += cut_all(editor, ids)?;
        }
        if editor.scene().level.id != current {
            editor.execute(&SwitchLevelCommand { to: current })?;
        }
        Ok(())
    })();
    match result {
        Ok(()) => {
            editor.commit_transaction();
            Ok(fixed)
        }
        Err(e) => {
            editor.rollback_transaction()?;
            Err(e)
        }
    }
}

/// Cuts every redundant overlapping piece on the current level, inside
/// the caller's transaction. Returns how many.
fn cut_all(editor: &mut SceneEditor, ids: &mut dyn IdGenerator) -> Result<usize, CommandError> {
    let mut fixed = 0;
    // Each cut changes the walls, so look again after every one.
    while let Some(o) = overlaps(editor.scene()).into_iter().find(|o| !o.ambiguous) {
        cut(editor, ids, &o)?;
        fixed += 1;
        if fixed > 10_000 {
            break;
        }
    }
    Ok(fixed)
}

#[cfg(test)]
mod tests {
    use mapsloth_domain::{door::DoorState, opaque::Opaque, wall::Blocking};

    use super::*;
    use crate::{document::new_scene, levels, ports::SequentialIdGenerator};

    fn wall(id: u128, points: &[(f64, f64)]) -> Wall {
        Wall {
            id: WallId(id),
            points: points.iter().map(|&(x, y)| Point::new(x, y)).collect(),
            blocks: Blocking::WALL,
            levels: Vec::new(),
            style: None,
            thickness: None,
            shadow: false,
            one_way: None,
            proximity: None,
            opaque: Opaque::default(),
        }
    }

    fn door(id: u128, wall: u128, segment: usize, span: (f64, f64)) -> Door {
        Door {
            id: DoorId(id),
            wall: WallId(wall),
            segment,
            span,
            kind: DoorKind::Door,
            state: DoorState::Open,
            art: None,
            animation: Default::default(),
            sound: None,
            opaque: Opaque::default(),
        }
    }

    /// A room wall with a door at x 4–5, and a stray wall over 2..8 on top.
    fn stacked() -> (SceneEditor, SequentialIdGenerator) {
        let mut ids = SequentialIdGenerator::default();
        let mut scene = new_scene(&mut ids);
        scene
            .walls
            .push(wall(1, &[(0.0, 0.0), (10.0, 0.0), (10.0, 5.0)]));
        scene.doors.push(door(1, 1, 0, (0.4, 0.5)));
        scene.walls.push(wall(2, &[(0.0, 3.0), (0.0, 0.0)]));
        scene
            .walls
            .push(wall(3, &[(2.0, 5.0), (2.0, 0.0), (8.0, 0.0), (8.0, -3.0)]));
        scene.doors.push(door(2, 3, 2, (0.0, 0.5)));
        (SceneEditor::new(scene), ids)
    }

    #[test]
    fn a_wall_over_a_door_is_found() {
        let (editor, _) = stacked();
        let found = overlaps(editor.scene());
        assert_eq!(found.len(), 1, "touching ends aren't overlaps: {found:?}");
        let o = &found[0];
        assert_eq!(
            (o.kept, o.cut),
            (WallId(1), WallId(3)),
            "the door's wall stays"
        );
        assert!(o.blocks_door && !o.ambiguous);
        assert_eq!((o.from, o.to), (Point::new(2.0, 0.0), Point::new(8.0, 0.0)));
    }

    #[test]
    fn fixing_cuts_the_stray_piece_keeps_doors_and_undoes_in_one_step() {
        let (mut editor, mut ids) = stacked();
        let before = editor.scene().clone();
        assert_eq!(fix_overlaps(&mut editor, &mut ids).unwrap(), 1);
        let scene = editor.scene();
        assert!(overlaps(scene).is_empty());
        let w3 = scene.wall(WallId(3)).unwrap();
        assert_eq!(w3.points, [Point::new(2.0, 5.0), Point::new(2.0, 0.0)]);
        let rest = scene.walls.last().unwrap();
        assert_eq!(rest.points, [Point::new(8.0, 0.0), Point::new(8.0, -3.0)]);
        let moved = scene.door(DoorId(2)).unwrap();
        assert_eq!(
            (moved.wall, moved.segment, moved.span),
            (rest.id, 0, (0.0, 0.5))
        );
        assert_eq!(scene.door(DoorId(1)).unwrap().wall, WallId(1));
        editor.undo().unwrap();
        assert_eq!(editor.scene(), &before);
    }

    #[test]
    fn exact_duplicates_vanish_and_crossing_walls_are_fine() {
        let mut ids = SequentialIdGenerator::default();
        let mut scene = new_scene(&mut ids);
        scene.walls.push(wall(1, &[(0.0, 0.0), (5.0, 0.0)]));
        scene.walls.push(wall(2, &[(5.0, 0.0), (0.0, 0.0)]));
        scene.walls.push(wall(3, &[(2.0, -2.0), (2.0, 2.0)]));
        let mut editor = SceneEditor::new(scene);
        assert_eq!(fix_overlaps(&mut editor, &mut ids).unwrap(), 1);
        let ids_left: Vec<WallId> = editor.scene().walls.iter().map(|w| w.id).collect();
        assert_eq!(ids_left, [WallId(1), WallId(3)]);
    }

    #[test]
    fn every_level_is_fixed_in_one_step_and_the_current_one_stays() {
        let mut ids = SequentialIdGenerator::default();
        let mut editor = SceneEditor::new(new_scene(&mut ids));
        let ground = editor.scene().level.id;
        let cellar = levels::add_level(&mut editor, &mut ids, "Cellar").unwrap();
        levels::switch_level(&mut editor, ground).unwrap();
        let mut scene = editor.scene().clone();
        for (n, level) in [(1, ground), (3, cellar)] {
            let mut a = wall(n, &[(0.0, 0.0), (5.0, 0.0)]);
            let mut b = wall(n + 1, &[(5.0, 0.0), (0.0, 0.0)]);
            a.levels = vec![level];
            b.levels = vec![level];
            scene.walls.extend([a, b]);
        }
        let mut editor = SceneEditor::new(scene);
        let before = editor.scene().clone();
        assert_eq!(
            fix_overlaps_on_every_level(&mut editor, &mut ids).unwrap(),
            2
        );
        assert_eq!(editor.scene().walls.len(), 2);
        assert_eq!(editor.scene().level.id, ground, "still on the ground floor");
        assert!(editor.undo().unwrap());
        assert_eq!(editor.scene(), &before, "one undo step");
    }

    #[test]
    fn doors_narrower_than_a_cell_are_pointed_out_but_not_windows() {
        let mut ids = SequentialIdGenerator::default();
        let mut scene = new_scene(&mut ids);
        scene.walls.push(wall(1, &[(0.0, 0.0), (10.0, 0.0)]));
        scene.doors.push(door(1, 1, 0, (0.4, 0.5)));
        scene.doors.push(door(2, 1, 0, (0.6, 0.65)));
        let mut window = door(3, 1, 0, (0.7, 0.75));
        window.kind = DoorKind::Window;
        scene.doors.push(window);
        let narrow = narrow_doors(&scene);
        assert_eq!(narrow.len(), 1, "{narrow:?}");
        assert_eq!(narrow[0].door, DoorId(2));
        assert!((narrow[0].width - 0.5).abs() < 1e-9);
    }

    #[test]
    fn doors_on_both_walls_are_left_for_the_user() {
        let mut ids = SequentialIdGenerator::default();
        let mut scene = new_scene(&mut ids);
        scene.walls.push(wall(1, &[(0.0, 0.0), (10.0, 0.0)]));
        scene.walls.push(wall(2, &[(0.0, 0.0), (10.0, 0.0)]));
        scene.doors.push(door(1, 1, 0, (0.4, 0.5)));
        scene.doors.push(door(2, 2, 0, (0.4, 0.5)));
        let mut editor = SceneEditor::new(scene);
        assert!(overlaps(editor.scene())[0].ambiguous);
        assert_eq!(fix_overlaps(&mut editor, &mut ids).unwrap(), 0);
        assert_eq!(editor.scene().walls.len(), 2);
    }
}
