//! Use case: light sources (Light tool, Select tool) and the area each one
//! lights, clipped by walls, for the light preview.

use std::f64::consts::{PI, TAU};

use mapsloth_domain::{
    color::Color,
    command::{
        AddLightCommand, Command, CommandError, CompositeCommand, RemoveLightCommand,
        SetLightCommand,
    },
    door::DoorKind,
    geometry::Point,
    id::LightId,
    light::{FULL_CIRCLE, Light},
    scene::Scene,
    wall::{Block, closest_on_segment},
};

use crate::{doors, editor::SceneEditor, ports::IdGenerator};

/// Adds a torch-like light at `position` (one undo step).
pub fn place_light(
    editor: &mut SceneEditor,
    ids: &mut dyn IdGenerator,
    position: Point,
    color: Option<Color>,
) -> Result<LightId, CommandError> {
    let id = LightId(ids.next_id());
    let mut light = Light::torch(id, position);
    light.levels = vec![editor.scene().level.id];
    if let Some(color) = color {
        light.color = color;
    }
    editor.execute(&AddLightCommand { light, at: None })?;
    Ok(id)
}

/// The light whose center is nearest to `p`, within `reach`.
pub fn light_at(scene: &Scene, p: Point, reach: f64) -> Option<LightId> {
    scene
        .level_lights()
        .map(|l| (l.id, l.position.distance(p)))
        .filter(|(_, d)| *d <= reach)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(id, _)| id)
}

/// Changes light `id` with `change` (one step; within a transaction part of it).
pub fn edit_light(
    editor: &mut SceneEditor,
    id: LightId,
    change: impl FnOnce(&mut Light),
) -> Result<(), CommandError> {
    let mut light = editor
        .scene()
        .light(id)
        .cloned()
        .ok_or(CommandError::UnknownLight(id))?;
    change(&mut light);
    light.dim = light.dim.max(0.5);
    light.bright = light.bright.clamp(0.0, light.dim);
    light.angle = light.angle.clamp(MIN_BEAM, FULL_CIRCLE);
    light.rotation = whole(light.rotation.rem_euclid(360.0)) % 360.0;
    editor.execute(&SetLightCommand { light })
}

/// The narrowest beam, in degrees.
pub const MIN_BEAM: f64 = 1.0;

/// `degrees`, landing exactly on whole degrees after many small turns.
fn whole(degrees: f64) -> f64 {
    if (degrees - degrees.round()).abs() < 1e-6 {
        degrees.round()
    } else {
        degrees
    }
}

/// Turns light `id` by `degrees` clockwise (one step; within a
/// transaction part of it).
pub fn turn_light(editor: &mut SceneEditor, id: LightId, degrees: f64) -> Result<(), CommandError> {
    edit_light(editor, id, |l| l.rotation += degrees)
}

/// Grows (factor > 1) or shrinks both radii of light `id`.
pub fn scale_light(editor: &mut SceneEditor, id: LightId, factor: f64) -> Result<(), CommandError> {
    edit_light(editor, id, |l| {
        l.bright *= factor;
        l.dim *= factor;
    })
}

/// Grows (factor > 1) or shrinks every light on the current level, as one
/// undo step. Returns how many lights changed.
pub fn scale_level_lights(editor: &mut SceneEditor, factor: f64) -> Result<usize, CommandError> {
    let base: Vec<Light> = editor.scene().level_lights().cloned().collect();
    scale_lights_from(editor, &base, factor)
}

/// Sets each of `base`'s lights to its radii there times `factor` (at least
/// half a cell), as one undo step; for a slider that scales from where the
/// lights were when the drag started. Returns how many lights changed.
pub fn scale_lights_from(
    editor: &mut SceneEditor,
    base: &[Light],
    factor: f64,
) -> Result<usize, CommandError> {
    let commands: Vec<Box<dyn Command>> = base
        .iter()
        .filter(|l| editor.scene().light(l.id).is_some())
        .map(|l| {
            let mut light = l.clone();
            light.dim = (light.dim * factor).max(0.5);
            light.bright = (light.bright * factor).clamp(0.0, light.dim);
            Box::new(SetLightCommand { light }) as Box<dyn Command>
        })
        .collect();
    let count = commands.len();
    if count > 0 {
        editor.execute(&CompositeCommand {
            label: "scale lights",
            commands,
        })?;
    }
    Ok(count)
}

/// Removes light `id` (one undo step).
pub fn remove_light(editor: &mut SceneEditor, id: LightId) -> Result<(), CommandError> {
    editor.execute(&RemoveLightCommand { id })
}

/// Rays cast in addition to the ones at segment ends, so the outline
/// follows the radius circle where nothing blocks.
const CIRCLE_RAYS: usize = 72;

/// What a preview looks through walls with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sense {
    /// Light (light preview).
    Light,
    /// Sight (vision preview).
    Sight,
}

/// Segments that stop light: see [`blockers`].
pub fn light_blockers(scene: &Scene) -> Vec<(Point, Point)> {
    blockers(scene, Sense::Light)
}

/// Segments that stop `sense`: walls blocking it (fully or partially),
/// without the spans of open doors and of windows. One-way and proximity
/// walls count as blocking from everywhere; see [`blockers_from`].
pub fn blockers(scene: &Scene, sense: Sense) -> Vec<(Point, Point)> {
    collect_blockers(scene, sense, None)
}

/// Segments that stop `sense` coming from `origin` (a light, a viewer):
/// [`blockers`] without one-way walls seen from the side they let through
/// and proximity walls `origin` passes at its distance (ADR-0083, as
/// Foundry decides it).
pub fn blockers_from(scene: &Scene, sense: Sense, origin: Point) -> Vec<(Point, Point)> {
    collect_blockers(scene, sense, Some(origin))
}

fn collect_blockers(scene: &Scene, sense: Sense, origin: Option<Point>) -> Vec<(Point, Point)> {
    let mut out = Vec::new();
    for wall in scene.level_walls() {
        let level = match sense {
            Sense::Light => wall.blocks.light,
            Sense::Sight => wall.blocks.sight,
        };
        if level == Block::None {
            continue;
        }
        for (i, (a, b)) in wall.segments().enumerate() {
            if let (Some(o), Some(side)) = (origin, wall.one_way)
                && !side.blocks_from(a, b, o)
            {
                continue;
            }
            if let (Some(o), Some(p)) = (origin, wall.proximity)
                && p.passes(closest_on_segment(o, a, b).1)
            {
                continue;
            }
            // Gaps in this segment (also from doors of walls lying on it),
            // sorted fraction ranges.
            let gaps: Vec<(f64, f64)> = doors::gaps(scene, wall, i)
                .into_iter()
                .filter(|g| g.door.kind == DoorKind::Window || g.door.state.is_open())
                .map(|g| g.span)
                .collect();
            let at = |t: f64| Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
            let mut start = 0.0;
            for (g0, g1) in gaps {
                if g0 > start {
                    out.push((at(start), at(g0)));
                }
                start = start.max(g1);
            }
            if start < 1.0 {
                out.push((at(start), at(1.0)));
            }
        }
    }
    out
}

/// Distance along the ray from `o` in direction `d` to segment `a`–`b`.
fn ray_hit(o: Point, d: Point, a: Point, b: Point) -> Option<f64> {
    let e = Point::new(b.x - a.x, b.y - a.y);
    let denom = d.x * e.y - d.y * e.x;
    if denom.abs() < 1e-12 {
        return None;
    }
    let (wx, wy) = (a.x - o.x, a.y - o.y);
    let t = (wx * e.y - wy * e.x) / denom;
    let u = (wx * d.y - wy * d.x) / denom;
    (t >= 0.0 && (-1e-9..=1.0 + 1e-9).contains(&u)).then_some(t)
}

/// The area `light` lights, clipped by `blockers`: all around it (see
/// [`visibility`]), or for a beam a wedge starting at the light (ADR-0067).
pub fn lit_area(light: &Light, blockers: &[(Point, Point)]) -> Vec<Point> {
    if light.directional() {
        let width = light.angle.to_radians();
        beam(
            light.position,
            light.dim,
            light.heading() - width / 2.0,
            width,
            blockers,
        )
    } else {
        visibility(light.position, light.dim, blockers)
    }
}

/// The area lit from `origin` up to `radius`, as a polygon around it
/// (angle order), stopped by `blockers`.
pub fn visibility(origin: Point, radius: f64, blockers: &[(Point, Point)]) -> Vec<Point> {
    sweep(origin, radius, -PI, TAU, blockers)
}

/// The wedge lit from `origin` up to `radius` between the angles `start`
/// and `start + width` (radians, y down), stopped by `blockers`: the
/// origin, then the outline in angle order.
pub fn beam(
    origin: Point,
    radius: f64,
    start: f64,
    width: f64,
    blockers: &[(Point, Point)],
) -> Vec<Point> {
    let mut out = vec![origin];
    out.extend(sweep(origin, radius, start, width, blockers));
    out
}

/// Where rays from `origin` between `start` and `start + width` stop
/// (at `radius` or the first blocker), in angle order: rays at the
/// blockers' ends and evenly spread ones so the outline follows the circle.
fn sweep(
    origin: Point,
    radius: f64,
    start: f64,
    width: f64,
    blockers: &[(Point, Point)],
) -> Vec<Point> {
    let near: Vec<(Point, Point)> = blockers
        .iter()
        .copied()
        .filter(|(a, b)| closest_on_segment(origin, *a, *b).1 < radius)
        .collect();
    let full = width >= TAU - 1e-9;
    let steps = ((CIRCLE_RAYS as f64 * width / TAU).ceil() as usize).max(1);
    // Angles as offsets from `start`, so all rays sort into one sweep.
    let mut offsets: Vec<f64> = (0..steps)
        .map(|i| i as f64 / steps as f64 * width)
        .collect();
    if !full {
        offsets.push(width);
    }
    for (a, b) in &near {
        for p in [a, b] {
            let angle = (p.y - origin.y).atan2(p.x - origin.x);
            for d in [-1e-4, 0.0, 1e-4] {
                let offset = (angle + d - start).rem_euclid(TAU);
                if offset <= width {
                    offsets.push(offset);
                }
            }
        }
    }
    offsets.sort_by(f64::total_cmp);
    offsets
        .into_iter()
        .map(|offset| {
            let angle = start + offset;
            let d = Point::new(angle.cos(), angle.sin());
            let t = near
                .iter()
                .filter_map(|(a, b)| ray_hit(origin, d, *a, *b))
                .fold(radius, f64::min);
            Point::new(origin.x + d.x * t, origin.y + d.y * t)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use mapsloth_domain::wall::Blocking;

    use mapsloth_domain::door::DoorState;

    use super::*;
    use crate::{
        document::{Document, new_scene},
        doors,
        ports::SequentialIdGenerator,
        walls::{self, WallSnap},
    };

    fn far(p: Point, o: Point) -> f64 {
        p.distance(o)
    }

    #[test]
    fn a_slider_scales_from_the_start_and_not_compounding() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        place_light(doc.editor_mut(), &mut ids, Point::new(1.0, 1.0), None).unwrap();
        let base: Vec<Light> = doc.scene().lights.clone();
        for factor in [2.0, 1.5, 0.5] {
            scale_lights_from(doc.editor_mut(), &base, factor).unwrap();
        }
        let l = &doc.scene().lights[0];
        assert_eq!((l.bright, l.dim), (2.0, 4.0), "the last position counts");
    }

    #[test]
    fn all_lights_of_the_level_scale_in_one_undo_step() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        for x in [1.0, 5.0] {
            place_light(doc.editor_mut(), &mut ids, Point::new(x, 1.0), None).unwrap();
        }
        let before = doc.scene().clone();
        assert_eq!(scale_level_lights(doc.editor_mut(), 0.5).unwrap(), 2);
        assert!(
            doc.scene()
                .lights
                .iter()
                .all(|l| (l.bright, l.dim) == (2.0, 4.0))
        );
        scale_level_lights(doc.editor_mut(), 0.01).unwrap();
        assert!(
            doc.scene()
                .lights
                .iter()
                .all(|l| l.dim == 0.5 && l.bright <= l.dim),
            "never below half a cell"
        );
        doc.editor_mut().undo().unwrap();
        doc.editor_mut().undo().unwrap();
        assert_eq!(doc.scene(), &before);
    }

    #[test]
    fn a_beam_lights_a_wedge_in_its_direction_stopped_by_walls() {
        let mut light = Light::torch(LightId(1), Point::new(0.0, 0.0));
        light.dim = 6.0;
        light.angle = 90.0;
        // Pointing right: a quarter turn counter-clockwise from straight down.
        light.rotation = 270.0;
        let area = lit_area(&light, &[]);
        assert_eq!(area[0], light.position, "the wedge starts at the light");
        for p in &area[1..] {
            assert!(
                p.x > 0.0 && p.y.abs() <= p.x + 1e-9,
                "{p:?} is outside the beam"
            );
            assert!((far(*p, light.position) - 6.0).abs() < 1e-9);
        }
        assert!(area.len() > 10, "the arc follows the circle");
        let wall = [(Point::new(3.0, -5.0), Point::new(3.0, 5.0))];
        let area = lit_area(&light, &wall);
        assert!(
            area.iter().all(|p| p.x <= 3.0 + 1e-9),
            "stopped by the wall"
        );
        light.angle = 360.0;
        assert_eq!(lit_area(&light, &[]).len(), CIRCLE_RAYS, "all around");
    }

    #[test]
    fn turning_a_light_lands_on_whole_degrees_and_wraps() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let id = place_light(doc.editor_mut(), &mut ids, Point::new(1.0, 1.0), None).unwrap();
        for _ in 0..30 {
            turn_light(doc.editor_mut(), id, -0.1).unwrap();
        }
        assert_eq!(doc.scene().light(id).unwrap().rotation, 357.0);
        edit_light(doc.editor_mut(), id, |l| l.angle = 0.0).unwrap();
        assert_eq!(doc.scene().light(id).unwrap().angle, MIN_BEAM);
    }

    #[test]
    fn unblocked_light_is_a_circle() {
        let poly = visibility(Point::new(0.0, 0.0), 5.0, &[]);
        assert_eq!(poly.len(), CIRCLE_RAYS);
        assert!(
            poly.iter()
                .all(|p| (far(*p, Point::default()) - 5.0).abs() < 1e-9)
        );
    }

    /// Twice the signed area: positive when the outline turns one way only.
    fn signed_area2(poly: &[Point]) -> f64 {
        (0..poly.len())
            .map(|i| {
                let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
                a.x * b.y - b.x * a.y
            })
            .sum()
    }

    #[test]
    fn the_outline_is_one_sweep_around_the_light() {
        // A corner of two walls next to the light, with endpoints at all angles.
        let walls = [
            (Point::new(-4.0, -4.0), Point::new(4.0, -4.0)),
            (Point::new(-4.0, -4.0), Point::new(-4.0, 4.0)),
        ];
        let poly = visibility(Point::new(0.0, 0.0), 8.0, &walls);
        let angles: Vec<f64> = poly.iter().map(|p| p.y.atan2(p.x)).collect();
        let turns = angles.windows(2).filter(|w| w[1] < w[0] - 1e-9).count();
        assert!(turns <= 1, "angles increase except for one wrap");
        let area = signed_area2(&poly).abs() / 2.0;
        // Lit area ≤ the full circle and > the free three quarters.
        assert!(area < PI * 64.0);
        assert!(area > 0.5 * PI * 64.0);
    }

    #[test]
    fn walls_cut_the_lit_area() {
        // A wall at x = 2 from y = -10 to 10: nothing to the right gets light.
        let wall = [(Point::new(2.0, -10.0), Point::new(2.0, 10.0))];
        let poly = visibility(Point::new(0.0, 0.0), 5.0, &wall);
        assert!(poly.iter().all(|p| p.x <= 2.0 + 1e-6));
        assert!(
            poly.iter().any(|p| (p.x + 5.0).abs() < 1e-6),
            "free to the left"
        );
    }

    #[test]
    fn one_way_and_proximity_walls_block_depending_on_the_source() {
        use mapsloth_domain::{
            command::SetWallCommand,
            wall::{OneWay, Proximity, ProximityMode, Wall},
        };
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        // A wall drawn left to right along y = 5.
        let points = [(0.0, 5.0), (8.0, 5.0)].map(|(x, y)| WallSnap::Grid(Point::new(x, y)));
        let wall = walls::add_wall(doc.editor_mut(), &mut ids, &points, Blocking::WALL).unwrap();
        let (above, below) = (Point::new(4.0, 2.0), Point::new(4.0, 9.0));
        let count =
            |doc: &Document, from: Point| blockers_from(doc.scene(), Sense::Light, from).len();
        assert_eq!((count(&doc, above), count(&doc, below)), (1, 1));
        // Walking right, above (y down) is the left side.
        let set = |doc: &mut Document, f: &dyn Fn(&mut Wall)| {
            let mut w = doc.scene().wall(wall).unwrap().clone();
            f(&mut w);
            doc.editor_mut()
                .execute(&SetWallCommand { wall: w })
                .unwrap();
        };
        set(&mut doc, &|w| w.one_way = Some(OneWay::Left));
        assert_eq!(
            (count(&doc, above), count(&doc, below)),
            (1, 0),
            "blocks from the left"
        );
        set(&mut doc, &|w| w.one_way = Some(OneWay::Right));
        assert_eq!((count(&doc, above), count(&doc, below)), (0, 1));
        // Seen through up close (within 4 cells): above is 3 away, below 4.
        set(&mut doc, &|w| {
            w.one_way = None;
            w.proximity = Some(Proximity {
                mode: ProximityMode::Near,
                distance: 3.5,
            });
        });
        assert_eq!((count(&doc, above), count(&doc, below)), (0, 1));
        set(&mut doc, &|w| {
            w.proximity = Some(Proximity {
                mode: ProximityMode::Far,
                distance: 3.5,
            });
        });
        assert_eq!(
            (count(&doc, above), count(&doc, below)),
            (1, 0),
            "blocks only up close"
        );
        assert_eq!(
            light_blockers(doc.scene()).len(),
            1,
            "without a source: blocks"
        );
    }

    #[test]
    fn open_doors_and_windows_let_light_through() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let points = [(0.0, 0.0), (8.0, 0.0)].map(|(x, y)| WallSnap::Grid(Point::new(x, y)));
        walls::add_wall(doc.editor_mut(), &mut ids, &points, Blocking::WALL).unwrap();
        assert_eq!(light_blockers(doc.scene()).len(), 1);
        let door = doors::place_door(
            doc.editor_mut(),
            &mut ids,
            Point::new(4.0, 0.0),
            0.5,
            2.0,
            DoorKind::Door,
            doors::DoorLook::default(),
        )
        .unwrap()
        .unwrap();
        assert_eq!(light_blockers(doc.scene()).len(), 1, "a closed door blocks");
        doors::edit_door(doc.editor_mut(), door, |d| d.state = DoorState::Open).unwrap();
        let open = light_blockers(doc.scene());
        assert_eq!(
            open,
            [
                (Point::new(0.0, 0.0), Point::new(3.0, 0.0)),
                (Point::new(5.0, 0.0), Point::new(8.0, 0.0))
            ]
        );
    }

    #[test]
    fn light_editing_keeps_radii_sane() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let id = place_light(doc.editor_mut(), &mut ids, Point::new(3.0, 3.0), None).unwrap();
        assert_eq!(light_at(doc.scene(), Point::new(3.2, 3.1), 0.5), Some(id));
        scale_light(doc.editor_mut(), id, 0.5).unwrap();
        let l = doc.scene().light(id).unwrap();
        assert_eq!((l.bright, l.dim), (2.0, 4.0));
        edit_light(doc.editor_mut(), id, |l| l.bright = 9.0).unwrap();
        assert_eq!(doc.scene().light(id).unwrap().bright, 4.0, "bright ≤ dim");
        remove_light(doc.editor_mut(), id).unwrap();
        assert!(doc.scene().lights.is_empty());
    }
}
