//! Use case: drawing and editing walls (Wall tool, Select tool). Walls snap
//! together: points join existing wall vertices or land on wall segments
//! (which then get a vertex there), and joined vertices move together.

use std::f64::consts::PI;

use mapsloth_domain::{
    command::{
        AddWallCommand, Command, CommandError, CompositeCommand, RemoveDoorCommand,
        RemoveWallCommand, SetDoorCommand, SetWallCommand,
    },
    door::{Door, DoorState},
    geometry::{Point, Transform},
    id::{PathId, WallId},
    opaque::Opaque,
    path::Path,
    scene::{ContentHash, PlacedObject, Scene},
    wall::{Blocking, Proximity, Wall, closest_on_segment},
};

use crate::{
    art, breach, doors,
    editor::SceneEditor,
    paths::{self, StripVertex},
    ports::{AssetLookup, IdGenerator},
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
        .map(|v| (v, v.distance(p)))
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
    add_styled_wall(editor, ids, points, blocks, WallLook::default())
}

/// How far a wall's shadow reaches beside it, in grid units (ADR-0133).
const SHADOW_REACH: f64 = 0.3;
/// How dark a wall's shadow is at the wall, 0 to 1.
pub const SHADOW: f32 = 0.45;
/// Triangles of a shadow's round end.
const SHADOW_ROUND: usize = 12;

/// How a wall is drawn: its wall texture (ADR-0042; `None`: not drawn) and
/// thickness in grid units (ADR-0048; `None`: as thick as the texture is
/// high).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WallLook {
    /// The wall texture.
    pub style: Option<ContentHash>,
    /// The thickness.
    pub thickness: Option<f64>,
    /// Whether it casts a shadow (ADR-0133).
    pub shadow: bool,
}

/// A usable thickness: finite and above zero, else `None` (the texture's).
fn valid_thickness(t: Option<f64>) -> Option<f64> {
    t.filter(|t| t.is_finite() && *t > 0.0)
}

/// [`add_wall`] drawn as `look` says.
pub fn add_styled_wall(
    editor: &mut SceneEditor,
    ids: &mut dyn IdGenerator,
    points: &[WallSnap],
    blocks: Blocking,
    look: WallLook,
) -> Result<WallId, CommandError> {
    let WallLook {
        style,
        thickness,
        shadow,
    } = look;
    let thickness = valid_thickness(thickness);
    let id = WallId(ids.next_id());
    let level = editor.scene().level.id;
    let mut path: Vec<Point> = Vec::new();
    for p in points.iter().map(|s| s.point()) {
        if path.last().is_none_or(|last| last.distance(p) > SAME) {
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
            style,
            thickness,
            shadow,
            one_way: None,
            proximity: None,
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
    if wall.points.iter().any(|v| v.distance(p) <= SAME) {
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
        .map(|(i, v)| (i, v.distance(p)))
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
        .filter(|w| w.points.iter().any(|v| v.distance(from) <= SAME))
        .map(|w| {
            let mut wall = w.clone();
            for v in &mut wall.points {
                if v.distance(from) <= SAME {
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

/// Draws wall `id` with the wall texture `style` (`None`: invisible). One undo step.
pub fn set_style(
    editor: &mut SceneEditor,
    id: WallId,
    style: Option<ContentHash>,
) -> Result<(), CommandError> {
    let mut wall = editor
        .scene()
        .wall(id)
        .cloned()
        .ok_or(CommandError::UnknownWall(id))?;
    if wall.style == style {
        return Ok(());
    }
    wall.style = style;
    editor.execute(&SetWallCommand { wall })
}

/// Draws wall `id` `thickness` thick (grid units; `None`: as thick as its
/// texture is high). One undo step; nothing if it didn't change.
pub fn set_thickness(
    editor: &mut SceneEditor,
    id: WallId,
    thickness: Option<f64>,
) -> Result<(), CommandError> {
    let mut wall = editor
        .scene()
        .wall(id)
        .cloned()
        .ok_or(CommandError::UnknownWall(id))?;
    let thickness = valid_thickness(thickness);
    if wall.thickness == thickness {
        return Ok(());
    }
    wall.thickness = thickness;
    editor.execute(&SetWallCommand { wall })
}

/// Whether wall `id` casts a shadow (ADR-0133). One undo step; nothing if
/// it didn't change.
pub fn set_shadow(editor: &mut SceneEditor, id: WallId, on: bool) -> Result<(), CommandError> {
    let mut wall = editor
        .scene()
        .wall(id)
        .cloned()
        .ok_or(CommandError::UnknownWall(id))?;
    if wall.shadow == on {
        return Ok(());
    }
    wall.shadow = on;
    editor.execute(&SetWallCommand { wall })
}

/// The look of the last wall drawn with a texture on the current level: what
/// a new wall there looks like by default (ADR-0133).
pub fn level_look(scene: &Scene) -> Option<WallLook> {
    let wall = scene.level_walls().rfind(|w| w.style.is_some())?;
    Some(WallLook {
        style: wall.style.clone(),
        thickness: wall.thickness,
        shadow: wall.shadow,
    })
}

/// Changes which side wall `id` blocks from (`one_way`; `None`: both) and
/// whether it passes sight and light depending on the source's distance
/// (`proximity`; `None`: never), ADR-0083: `edit` sets them, with the
/// wall's setters, so a setting from the file MapSloth doesn't know is
/// replaced (ADR-0089). One undo step; a distance below 0.1 cells becomes
/// 0.1.
pub fn set_senses(
    editor: &mut SceneEditor,
    id: WallId,
    edit: impl FnOnce(&mut Wall),
) -> Result<(), CommandError> {
    let old = editor
        .scene()
        .wall(id)
        .cloned()
        .ok_or(CommandError::UnknownWall(id))?;
    let mut edited = old.clone();
    edit(&mut edited);
    let mut wall = old.clone();
    wall.one_way = edited.one_way;
    wall.proximity = edited.proximity.map(|p| Proximity {
        distance: if p.distance.is_finite() {
            p.distance.max(0.1)
        } else {
            1.0
        },
        ..p
    });
    for field in [Wall::ONE_WAY, Wall::PROXIMITY] {
        if edited.opaque.unknown(field).is_none() {
            wall.opaque.forget(field);
        }
    }
    if wall == old {
        return Ok(());
    }
    editor.execute(&SetWallCommand { wall })
}

/// How thick wall `wall` is drawn, in grid units: its own thickness, else
/// its texture's height; `None` for walls without a texture.
pub fn drawn_thickness(assets: &dyn AssetLookup, wall: &Wall) -> Option<f64> {
    let texture = wall.style.as_ref()?;
    Some(
        valid_thickness(wall.thickness)
            .unwrap_or_else(|| assets.base_size(texture).y)
            .max(0.05),
    )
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

/// A piece of a wall's art: a strip of its texture, its ends ragged where
/// it meets a breach (ADR-0070).
#[derive(Debug, Clone, PartialEq)]
pub struct WallArt {
    /// The strip, as a path of the wall's texture.
    pub path: Path,
    /// Ragged start and end: the seed of their jagged edge.
    pub ragged: [Option<breach::Ragged>; 2],
    /// The texture's end piece at ends that meet no other wall, if its pack
    /// has one (ADR-0133); drawn over the strip.
    pub ends: Vec<PlacedObject>,
    /// The shadow it casts, if it does.
    pub shadow: Option<Shadow>,
}

/// Where a piece of a wall casts its shadow (ADR-0133).
#[derive(Debug, Clone, PartialEq)]
pub struct Shadow {
    /// The wall's own points: joined ends aren't closed as the art's are,
    /// or the shadows of two walls would show each other's corners.
    pub points: Vec<Point>,
    /// Whether it ends round at its start and end (at doors it is cut).
    pub round: [bool; 2],
    /// It goes around: the wall ends where it starts (that point is in
    /// `points` once), without an end.
    pub closed: bool,
}

impl Shadow {
    fn of(mut points: Vec<Point>, round: [bool; 2]) -> Self {
        let n = points.len();
        let closed = round == [true; 2] && n > 3 && points[0].distance(points[n - 1]) <= SAME;
        if closed {
            points.pop();
        }
        Self {
            points,
            round: round.map(|r| r && !closed),
            closed,
        }
    }
}

impl WallArt {
    /// Triangles of its shadow (ADR-0133; none if it casts none), drawn
    /// before any wall's art: [`SHADOW`] dark where `across` is halfway,
    /// fading to its edges like a path with [`WallArt::shadow_fade`].
    pub fn shadow_strip(&self) -> Vec<StripVertex> {
        let Some(Shadow {
            points,
            round,
            closed,
        }) = &self.shadow
        else {
            return Vec::new();
        };
        let n = points.len();
        if n < 2 {
            return Vec::new();
        }
        let path = Path {
            points: points.clone(),
            width: self.shadow_width(),
            closed: *closed,
            ..self.path.clone()
        };
        let mut out = paths::strip(&path);
        let ends = [(points[0], points[1]), (points[n - 1], points[n - 2])];
        for ((end, from), _) in ends.into_iter().zip(round).filter(|(_, round)| **round) {
            round_end(&mut out, end, from, path.width / 2.0);
        }
        out
    }

    /// The share of the shadow's half width it fades over.
    pub fn shadow_fade(&self) -> f64 {
        2.0 * SHADOW_REACH / self.shadow_width()
    }

    fn shadow_width(&self) -> f64 {
        self.path.width + 2.0 * SHADOW_REACH
    }

    /// Triangles covering the strip ([`paths::strip`]), its ragged ends
    /// cut back, crumbled and with rubble in front ([`breach`]).
    pub fn strip(&self) -> Vec<StripVertex> {
        let mut path = self.path.clone();
        let n = path.points.len();
        let width = path.width;
        let back = |end: Point, from: Point| {
            let l = end.distance(from).max(1e-9);
            let k = (breach::CUT_BACK * width / l).min(0.45);
            Point::new(end.x + (from.x - end.x) * k, end.y + (from.y - end.y) * k)
        };
        if n < 2 {
            return paths::strip(&path);
        }
        if self.ragged[0].is_some() {
            path.points[0] = back(path.points[0], path.points[1]);
        }
        if self.ragged[1].is_some() {
            path.points[n - 1] = back(path.points[n - 1], path.points[n - 2]);
        }
        let mut out = paths::strip(&path);
        if out.len() < 6 {
            return out;
        }
        let total = out.iter().map(|v| v.along).fold(0.0, f64::max);
        let corner = |along: f64, across: f64| {
            out.iter()
                .find(|v| (v.along - along).abs() < 1e-9 && (v.across - across).abs() < 1e-9)
                .map(|v| v.position)
        };
        let ends = [
            (self.ragged[0], 0.0, -1.0, path.points[0], path.points[1]),
            (
                self.ragged[1],
                total,
                1.0,
                path.points[n - 1],
                path.points[n - 2],
            ),
        ];
        let mut extra = Vec::new();
        for (seed, along, sense, end, from) in ends {
            let (Some(seed), Some(left), Some(right)) =
                (seed, corner(along, 0.0), corner(along, 1.0))
            else {
                continue;
            };
            let l = end.distance(from).max(1e-9);
            let out_dir = Point::new((end.x - from.x) / l, (end.y - from.y) / l);
            let end = breach::End {
                left,
                right,
                out: out_dir,
                along,
                sense,
                width,
            };
            extra.extend(breach::ragged_end(&end, seed));
        }
        out.extend(extra);
        out
    }
}

/// Closes a shadow's strip, which comes from `from`, with half a disc
/// around `end`: its middle as dark as the strip's, its rim faded out.
fn round_end(out: &mut Vec<StripVertex>, end: Point, from: Point, radius: f64) {
    let away = (end.y - from.y).atan2(end.x - from.x);
    let vertex = |position: Point, across: f64| StripVertex {
        position,
        along: 0.0,
        across,
    };
    let rim = |i: usize| {
        let turn = away + PI * (i as f64 / SHADOW_ROUND as f64 - 0.5);
        Point::new(end.x + radius * turn.cos(), end.y + radius * turn.sin())
    };
    for i in 0..SHADOW_ROUND {
        out.extend([
            vertex(end, 0.5),
            vertex(rim(i), 0.0),
            vertex(rim(i + 1), 0.0),
        ]);
    }
}

/// Whether end `p` of `wall` meets a wall of its level (or its own other
/// end).
fn meets_a_wall(scene: &Scene, wall: &Wall, p: Point) -> bool {
    let closed = wall.points.len() > 2
        && wall.points[0].distance(wall.points[wall.points.len() - 1]) <= SAME;
    closed
        || scene
            .level_walls()
            .filter(|w| w.id != wall.id && w.style.is_some())
            .any(|w| {
                w.segments()
                    .any(|(a, b)| closest_on_segment(p, a, b).1 <= SAME)
            })
}

/// The end piece `texture` beyond a wall's end at `end` (which comes from
/// `from`), as high as the wall is thick. The image's left side joins the
/// wall, and its top is where the wall texture's is: strips have it on the
/// right of the way they go ([`paths::strip`]), so the image is turned half
/// way round, and mirrored at the wall's end but not at its `start`.
fn end_piece(
    assets: &dyn AssetLookup,
    texture: ContentHash,
    (end, from): (Point, Point),
    thickness: f64,
    start: bool,
) -> PlacedObject {
    let base = assets.base_size(&texture);
    let scale = thickness / base.y.max(0.01);
    let long = base.x * scale;
    let l = end.distance(from).max(1e-9);
    let (dx, dy) = ((end.x - from.x) / l, (end.y - from.y) / l);
    // The wall's own direction, against the way out at its start.
    let along = if start { (-dx, -dy) } else { (dx, dy) };
    let transform = Transform {
        position: Point::new(end.x + dx * long / 2.0, end.y + dy * long / 2.0),
        rotation: along.1.atan2(along.0).to_degrees() + 180.0,
        scale: Point::new(scale, scale),
        mirror: !start,
    };
    art::object(&texture, transform)
}

/// The strips wall `wall` is drawn with, as paths of its texture (ADR-0042):
/// cut at doors (also doors of walls lying on it), as thick as
/// [`drawn_thickness`], with free ends extended by half that so meeting
/// walls close; ragged where they meet a breach (ADR-0070). Empty for
/// walls without a style.
pub fn art(scene: &Scene, assets: &dyn AssetLookup, wall: &Wall) -> Vec<WallArt> {
    let (Some(texture), Some(thickness)) = (&wall.style, drawn_thickness(assets, wall)) else {
        return Vec::new();
    };
    // A breach (a broken opening without an image) leaves ragged ends.
    let ragged = |door: &Door, end: u64, gap: f64| {
        (door.state == DoorState::Broken && door.art.is_none()).then_some(breach::Ragged {
            seed: art::seed(door.id.0).wrapping_mul(2).wrapping_add(end),
            gap,
        })
    };
    // Pieces between door gaps: points, whether each end is free, ragged
    // ends.
    type Piece = (Vec<Point>, bool, bool, [Option<breach::Ragged>; 2]);
    let mut pieces: Vec<Piece> = Vec::new();
    let mut current = vec![wall.points[0]];
    let mut free_start = true;
    let mut ragged_start = None;
    for (i, (a, b)) in wall.segments().enumerate() {
        let at = |t: f64| Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
        let mut done = 0.0;
        for gap in doors::gaps(scene, wall, i) {
            let (g0, g1) = gap.span;
            if g1 <= done {
                continue;
            }
            current.push(at(g0.max(done)));
            let long = at(g0.max(done)).distance(at(g1));
            let ends = [ragged_start, ragged(gap.door, 0, long)];
            pieces.push((std::mem::take(&mut current), free_start, false, ends));
            current.push(at(g1));
            free_start = false;
            ragged_start = ragged(gap.door, 1, long);
            done = g1;
        }
        current.push(b);
    }
    pieces.push((current, free_start, true, [ragged_start, None]));
    let half = thickness / 2.0;
    let end_texture = assets.wall_end(texture);
    pieces
        .into_iter()
        .filter_map(|(mut points, free_start, free_end, ragged)| {
            points.dedup_by(|p, q| p.distance(*q) < 1e-9);
            if points.len() < 2 {
                return None;
            }
            let extend = |end: Point, from: Point| {
                let l = end.distance(from).max(1e-9);
                Point::new(
                    end.x + (end.x - from.x) / l * half,
                    end.y + (end.y - from.y) / l * half,
                )
            };
            let n = points.len();
            let mut ends = Vec::new();
            let shadow = wall
                .shadow
                .then(|| Shadow::of(points.clone(), [free_start, free_end]));
            for (free, i, next) in [(free_start, 0, 1), (free_end, n - 1, n - 2)] {
                if !free {
                    continue;
                }
                let (end, from) = (points[i], points[next]);
                match &end_texture {
                    Some(t) if !meets_a_wall(scene, wall, end) => {
                        let start = i == 0;
                        ends.push(end_piece(assets, t.clone(), (end, from), thickness, start));
                    }
                    _ => points[i] = extend(end, from),
                }
            }
            Some(WallArt {
                path: Path {
                    id: PathId(wall.id.0),
                    layer: None,
                    points,
                    width: thickness,
                    texture: texture.clone(),
                    closed: false,
                    smooth: false,
                    fade: 0.0,
                    opaque: Opaque::default(),
                },
                ragged,
                ends,
                shadow,
            })
        })
        .collect()
}

/// The strips of every wall on the current level that has a style, in wall
/// order (drawn above objects, ADR-0042).
pub fn level_art(scene: &Scene, assets: &dyn AssetLookup) -> Vec<WallArt> {
    scene
        .level_walls()
        .flat_map(|w| art(scene, assets, w))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use mapsloth_domain::door::DoorKind;

    use super::*;
    use crate::{
        document::{Document, new_scene},
        ports::{DecodedImage, SequentialIdGenerator},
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

    /// Wall textures half a cell thick.
    struct Thin;

    impl AssetLookup for Thin {
        fn base_size(&self, _: &ContentHash) -> Point {
            Point::new(8.0, 0.5)
        }
        fn texture(&self, _: &ContentHash) -> Option<Arc<DecodedImage>> {
            None
        }
        fn colorable(&self, _: &ContentHash) -> bool {
            false
        }
    }

    #[test]
    fn wall_art_is_cut_at_doors_and_closes_at_free_ends() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let points = [grid(0.0, 0.0), grid(8.0, 0.0), grid(8.0, 2.0)];
        let id = add_wall(doc.editor_mut(), &mut ids, &points, Blocking::WALL).unwrap();
        let texture = ContentHash::parse(&format!("sha256-{}", "7".repeat(64))).unwrap();
        let scene = doc.scene();
        assert!(
            art(scene, &Thin, scene.wall(id).unwrap()).is_empty(),
            "no style, no art"
        );
        let mut wall = scene.wall(id).unwrap().clone();
        wall.style = Some(texture.clone());
        doc.editor_mut().execute(&SetWallCommand { wall }).unwrap();
        doors::place_door(
            doc.editor_mut(),
            &mut ids,
            Point::new(4.0, 0.0),
            0.5,
            2.0,
            DoorKind::Door,
            doors::DoorLook::default(),
        )
        .unwrap();
        let scene = doc.scene();
        let pieces = art(scene, &Thin, scene.wall(id).unwrap());
        assert_eq!(pieces.len(), 2, "split at the door");
        assert_eq!(
            pieces[0].path.points,
            [Point::new(-0.25, 0.0), Point::new(3.0, 0.0)]
        );
        assert_eq!(
            pieces[1].path.points,
            [
                Point::new(5.0, 0.0),
                Point::new(8.0, 0.0),
                Point::new(8.0, 2.25)
            ],
            "the corner stays mitred, the free end grows by half the thickness"
        );
        assert_eq!(
            (pieces[1].path.width, &pieces[1].path.texture),
            (0.5, &texture)
        );
        assert_eq!(level_art(scene, &Thin).len(), 2);

        // Broken, the door is a breach: the strips end ragged there.
        let door = scene.doors[0].id;
        doors::break_door(doc.editor_mut(), door).unwrap();
        let scene = doc.scene();
        let pieces = art(scene, &Thin, scene.wall(id).unwrap());
        assert_eq!(
            pieces
                .iter()
                .map(|p| p.ragged.map(|r| r.is_some()))
                .collect::<Vec<_>>(),
            [[false, true], [true, false]]
        );
        let plain = paths::strip(&pieces[0].path);
        let ragged = pieces[0].strip();
        assert!(ragged.len() > plain.len(), "crumbled edge and rubble added");
        let reach = |s: &[StripVertex]| s.iter().map(|v| v.position.x).fold(f64::MIN, f64::max);
        assert!(reach(&ragged) > 3.0, "it reaches into the breach");
        assert!(reach(&ragged) <= 3.0 + 2.5 * 0.5, "but not far");
        let solid = ragged
            .iter()
            .take(plain.len())
            .map(|v| v.position.x)
            .fold(f64::MIN, f64::max);
        assert!(solid < 3.0, "the strip itself is cut back");
        assert!(doc.editor_mut().undo().unwrap());

        // Its own thickness wins over the texture's height.
        set_thickness(doc.editor_mut(), id, Some(0.2)).unwrap();
        let scene = doc.scene();
        let pieces = art(scene, &Thin, scene.wall(id).unwrap());
        assert_eq!(pieces[1].path.width, 0.2);
        assert_eq!(
            pieces[1].path.points.last(),
            Some(&Point::new(8.0, 2.1)),
            "the free end grows by half the new thickness"
        );
        set_thickness(doc.editor_mut(), id, Some(-1.0)).unwrap();
        assert_eq!(
            doc.scene().wall(id).unwrap().thickness,
            None,
            "invalid: the texture's"
        );
    }

    /// Half-cell textures with an end piece half as long as it is high.
    struct Ended;

    fn texture(c: char) -> ContentHash {
        ContentHash::parse(&format!("sha256-{}", c.to_string().repeat(64))).unwrap()
    }

    impl AssetLookup for Ended {
        fn base_size(&self, h: &ContentHash) -> Point {
            Point::new(if *h == texture('e') { 0.25 } else { 8.0 }, 0.5)
        }
        fn texture(&self, _: &ContentHash) -> Option<Arc<DecodedImage>> {
            None
        }
        fn colorable(&self, _: &ContentHash) -> bool {
            false
        }
        fn wall_end(&self, _: &ContentHash) -> Option<ContentHash> {
            Some(texture('e'))
        }
    }

    fn styled(doc: &mut Document, ids: &mut SequentialIdGenerator, points: &[WallSnap]) -> WallId {
        let look = WallLook {
            style: Some(texture('7')),
            thickness: Some(1.0),
            shadow: true,
        };
        add_styled_wall(doc.editor_mut(), ids, points, Blocking::WALL, look).unwrap()
    }

    #[test]
    fn a_free_end_gets_the_packs_end_piece_and_a_joined_one_closes() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let id = styled(&mut doc, &mut ids, &[grid(1.0, 1.0), grid(5.0, 1.0)]);
        let scene = doc.scene();
        let pieces = art(scene, &Ended, scene.wall(id).unwrap());
        assert_eq!(pieces[0].path.points, scene.wall(id).unwrap().points);
        let [start, end] = pieces[0].ends.as_slice() else {
            panic!("both ends: {:?}", pieces[0].ends);
        };
        // Twice as thick as the texture is high: the end piece grows along.
        assert_eq!(start.transform.position, Point::new(0.75, 1.0));
        assert_eq!(end.transform.position, Point::new(5.25, 1.0));
        assert_eq!(end.transform.scale, Point::new(2.0, 2.0));
        assert_eq!(
            (start.transform.rotation, end.transform.rotation),
            (180.0, 180.0)
        );
        assert!(!start.transform.mirror && end.transform.mirror);

        // Another wall goes on there: no end piece, the corner closes.
        styled(&mut doc, &mut ids, &[grid(5.0, 1.0), grid(5.0, 4.0)]);
        let scene = doc.scene();
        let pieces = art(scene, &Ended, scene.wall(id).unwrap());
        assert_eq!(pieces[0].ends.len(), 1);
        assert_eq!(pieces[0].path.points[1], Point::new(5.5, 1.0));
        // Its shadow keeps to the wall's own points.
        let shadow = pieces[0].shadow.as_ref().unwrap();
        assert_eq!(shadow.points, scene.wall(id).unwrap().points);
        assert_eq!(shadow.round, [true, true]);
    }

    #[test]
    fn a_shadow_is_wider_than_its_wall_and_round_at_free_ends() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let id = styled(&mut doc, &mut ids, &[grid(1.0, 1.0), grid(5.0, 1.0)]);
        let shadow = |doc: &Document| {
            let scene = doc.scene();
            art(scene, &Ended, scene.wall(id).unwrap())[0].shadow_strip()
        };
        let strip = shadow(&doc);
        let far = |f: fn(&StripVertex) -> f64| strip.iter().map(f).fold(f64::MIN, f64::max);
        assert!((far(|v| v.position.y) - 1.8).abs() < 1e-9);
        assert!((far(|v| v.position.x) - 5.8).abs() < 1e-9);
        set_shadow(doc.editor_mut(), id, false).unwrap();
        assert!(shadow(&doc).is_empty());
    }

    #[test]
    fn the_shadow_of_a_closed_wall_goes_around_without_ends() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let around = [(1.0, 1.0), (5.0, 1.0), (5.0, 4.0), (1.0, 4.0), (1.0, 1.0)];
        let id = styled(&mut doc, &mut ids, &around.map(|(x, y)| grid(x, y)));
        let scene = doc.scene();
        let pieces = art(scene, &Ended, scene.wall(id).unwrap());
        let shadow = pieces[0].shadow.as_ref().unwrap();
        assert!(shadow.closed && shadow.points.len() == 4);
        // The corner it starts at is mitred like the others.
        let strip = pieces[0].shadow_strip();
        let far = |p: Point| {
            strip
                .iter()
                .any(|v| v.across != 0.5 && v.position.distance(p) < 1e-9)
        };
        assert!(far(Point::new(0.2, 0.2)) && far(Point::new(5.8, 4.8)));
    }

    #[test]
    fn a_level_looks_like_its_last_drawn_wall() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        assert_eq!(level_look(doc.scene()), None);
        styled(&mut doc, &mut ids, &[grid(1.0, 1.0), grid(5.0, 1.0)]);
        let logical = [grid(1.0, 5.0), grid(5.0, 5.0)];
        add_wall(doc.editor_mut(), &mut ids, &logical, Blocking::WALL).unwrap();
        let look = level_look(doc.scene()).unwrap();
        assert_eq!(look.style, Some(texture('7')));
        assert!(look.shadow);
    }
}
