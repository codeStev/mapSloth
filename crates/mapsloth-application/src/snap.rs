//! Use case: snapping objects to the grid and to each other while placing,
//! moving and scaling.

use std::collections::HashSet;

use mapsloth_domain::{
    geometry::{Point, Rect, Transform},
    id::ObjectId,
    scene::{ContentHash, GridKind, PlacedObject, Scene},
};

use crate::{hex, ports::AssetLookup, walls};

/// How positions snap to the grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SnapMode {
    /// Free positioning.
    Off,
    /// Bounding-box edges on cell lines, so objects fill whole cells.
    #[default]
    Cells,
    /// Bounding-box edges on cell lines or half-cell lines.
    HalfCells,
    /// Object centers on cell centers, corners or edge midpoints.
    Centers,
}

impl SnapMode {
    /// All modes in menu order.
    pub const ALL: [SnapMode; 4] = [Self::Off, Self::Cells, Self::HalfCells, Self::Centers];
}

/// What snapping applies to a drag.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SnapSettings {
    /// Grid snapping.
    pub mode: SnapMode,
    /// Whether edges and centers of nearby objects attract.
    pub objects: bool,
    /// Attraction distance for object snapping, in grid units (depends on
    /// zoom, so the caller converts a pixel distance).
    pub threshold: f64,
}

/// The snapping for putting new assets down (placing, stamping, dropping
/// from the library): where they are put, without grid snapping, unless
/// Ctrl is held, which snaps them to the grid (the chosen mode; cells if
/// it is off). Snapping to other objects follows its own setting.
pub fn for_placing(snap: SnapSettings, ctrl: bool) -> SnapSettings {
    let mode = match (ctrl, snap.mode) {
        (false, _) => SnapMode::Off,
        (true, SnapMode::Off) => SnapMode::Cells,
        (true, mode) => mode,
    };
    SnapSettings { mode, ..snap }
}

/// Where a new asset goes (see [`place`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Placement {
    /// Position and turn.
    pub transform: Transform,
    /// The guides to show.
    pub guides: Vec<Guide>,
    /// It hangs on a wall, which sets its turn.
    pub on_wall: bool,
}

/// Where a new `asset` goes when put down at `at`: hung flush on a wall
/// if it is wall-mounted, snapping is on and a wall is within `wall_reach`
/// of its back edge; else centered at `at` and snapped (ignoring the
/// objects in `exclude`). Returns the transform and the guides to show.
pub fn placement(
    scene: &Scene,
    assets: &dyn AssetLookup,
    asset: &ContentHash,
    at: Point,
    exclude: &[ObjectId],
    settings: SnapSettings,
    wall_reach: f64,
) -> (Transform, Vec<Guide>) {
    let p = place(scene, assets, asset, at, exclude, settings, wall_reach);
    (p.transform, p.guides)
}

/// [`placement`], also telling whether the asset hangs on a wall.
pub fn place(
    scene: &Scene,
    assets: &dyn AssetLookup,
    asset: &ContentHash,
    at: Point,
    exclude: &[ObjectId],
    settings: SnapSettings,
    wall_reach: f64,
) -> Placement {
    let size = assets.base_size(asset);
    let snapping = settings.mode != SnapMode::Off || settings.objects;
    if snapping
        && assets.wall_mounted(asset)
        && let Some((position, rotation)) =
            walls::hang_on_wall(scene, at, size, size.y / 2.0 + wall_reach)
    {
        let transform = Transform {
            rotation,
            ..Transform::at(position)
        };
        return Placement {
            transform,
            guides: Vec::new(),
            on_wall: true,
        };
    }
    let rect = Rect::spanning(
        Point::new(at.x - size.x / 2.0, at.y - size.y / 2.0),
        Point::new(at.x + size.x / 2.0, at.y + size.y / 2.0),
    );
    let snapped = snap(scene, assets, exclude, rect, settings);
    let position = Point::new(at.x + snapped.delta.x, at.y + snapped.delta.y);
    Placement {
        transform: Transform::at(position),
        guides: snapped.guides,
        on_wall: false,
    }
}

/// An alignment guide shown while object snapping is active.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Guide {
    /// A vertical line at this x.
    Vertical(f64),
    /// A horizontal line at this y.
    Horizontal(f64),
}

/// The result of snapping a bounding box.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Snapped {
    /// Offset to add to the bounding box (and every object in it).
    pub delta: Point,
    /// Guides for the axes that snapped to other objects.
    pub guides: Vec<Guide>,
}

/// Axis-aligned bounding box of an object's outline (its rotated
/// rectangle, or the clipped piece of it).
pub fn object_bounds(o: &PlacedObject, assets: &dyn AssetLookup) -> Rect {
    let outline = o.outline(assets.base_size(&o.asset));
    let first = outline.first().copied().unwrap_or(o.transform.position);
    outline.iter().fold(Rect::spanning(first, first), |r, &c| {
        union(r, Rect::spanning(c, c))
    })
}

/// Bounding box of the given objects; `None` if none of them exists.
pub fn bounds(scene: &Scene, assets: &dyn AssetLookup, ids: &[ObjectId]) -> Option<Rect> {
    ids.iter()
        .filter_map(|id| scene.object(*id))
        .map(|o| object_bounds(o, assets))
        .reduce(union)
}

/// The smallest rectangle containing `a` and `b`.
pub fn union(a: Rect, b: Rect) -> Rect {
    Rect {
        min: Point::new(a.min.x.min(b.min.x), a.min.y.min(b.min.y)),
        max: Point::new(a.max.x.max(b.max.x), a.max.y.max(b.max.y)),
    }
}

/// Snaps `rect` (the bounding box of what is being dragged): per axis, to
/// the nearest edge or center of another visible object within the
/// threshold, otherwise to the grid. `moving` objects are ignored as targets.
pub fn snap(
    scene: &Scene,
    assets: &dyn AssetLookup,
    moving: &[ObjectId],
    rect: Rect,
    settings: SnapSettings,
) -> Snapped {
    let (mut x, mut y) = match scene.grid.kind {
        GridKind::Square => (
            grid_axis(rect.min.x, rect.max.x, settings.mode).map(|d| (d, None)),
            grid_axis(rect.min.y, rect.max.y, settings.mode).map(|d| (d, None)),
        ),
        // Hex grids: the box's center goes to a hex center (or corner).
        kind => {
            let center = Point::new(
                (rect.min.x + rect.max.x) / 2.0,
                (rect.min.y + rect.max.y) / 2.0,
            );
            let target = snap_point_on(kind, center, settings.mode);
            if settings.mode == SnapMode::Off {
                (None, None)
            } else {
                (
                    Some((target.x - center.x, None)),
                    Some((target.y - center.y, None)),
                )
            }
        }
    };
    if settings.objects && settings.threshold > 0.0 {
        let moving: HashSet<ObjectId> = moving.iter().copied().collect();
        let mut best_x: Option<(f64, f64)> = None;
        let mut best_y: Option<(f64, f64)> = None;
        for other in scene
            .visible_objects()
            .filter(|o| !moving.contains(&o.id))
            .map(|o| object_bounds(o, assets))
        {
            let overlaps_y = rect.min.y - settings.threshold <= other.max.y
                && other.min.y <= rect.max.y + settings.threshold;
            let overlaps_x = rect.min.x - settings.threshold <= other.max.x
                && other.min.x <= rect.max.x + settings.threshold;
            // Only objects in the same row (column) attract along x (y).
            if overlaps_y {
                closest(
                    &mut best_x,
                    rect.min.x,
                    rect.max.x,
                    other.min.x,
                    other.max.x,
                );
            }
            if overlaps_x {
                closest(
                    &mut best_y,
                    rect.min.y,
                    rect.max.y,
                    other.min.y,
                    other.max.y,
                );
            }
        }
        if let Some((d, line)) = best_x.filter(|(d, _)| d.abs() <= settings.threshold) {
            x = Some((d, Some(Guide::Vertical(line))));
        }
        if let Some((d, line)) = best_y.filter(|(d, _)| d.abs() <= settings.threshold) {
            y = Some((d, Some(Guide::Horizontal(line))));
        }
    }
    let (dx, gx) = x.unwrap_or((0.0, None));
    let (dy, gy) = y.unwrap_or((0.0, None));
    Snapped {
        delta: Point::new(dx, dy),
        guides: gx.into_iter().chain(gy).collect(),
    }
}

/// Updates `best` (offset, target line) with the closest match of the
/// span's edges and center to the other span's edges and center.
fn closest(best: &mut Option<(f64, f64)>, min: f64, max: f64, other_min: f64, other_max: f64) {
    let ours = [min, (min + max) / 2.0, max];
    let theirs = [other_min, (other_min + other_max) / 2.0, other_max];
    for a in ours {
        for b in theirs {
            let d = b - a;
            if best.is_none_or(|(best, _)| d.abs() < best.abs()) {
                *best = Some((d, b));
            }
        }
    }
}

/// Grid offset for one axis of a span, or `None` when grid snapping is off.
fn grid_axis(min: f64, max: f64, mode: SnapMode) -> Option<f64> {
    let to = |v: f64, step: f64, offset: f64| ((v - offset) / step).round() * step + offset - v;
    match mode {
        SnapMode::Off => None,
        SnapMode::Cells => Some(to(min, 1.0, 0.0)),
        SnapMode::HalfCells => Some(to(min, 0.5, 0.0)),
        SnapMode::Centers => Some(to((min + max) / 2.0, 0.5, 0.0)),
    }
}

/// Snaps a single point to a grid of `kind`: square grids as
/// [`snap_point`]; hex grids to hex centers (`Cells`, `Centers`) or centers
/// and corners (`HalfCells`); no grid leaves it.
pub fn snap_point_on(kind: GridKind, p: Point, mode: SnapMode) -> Point {
    match (kind, mode) {
        (_, SnapMode::Off) | (GridKind::None, _) => p,
        (GridKind::Square, _) => snap_point(p, mode),
        (hex_kind, SnapMode::HalfCells) => hex::nearest_center_or_corner(hex_kind, p),
        (hex_kind, _) => hex::nearest_center(hex_kind, p),
    }
}

/// Snaps a single point (e.g. a scale handle) to a square grid.
pub fn snap_point(p: Point, mode: SnapMode) -> Point {
    let step = match mode {
        SnapMode::Off => return p,
        SnapMode::Cells => 1.0,
        SnapMode::HalfCells | SnapMode::Centers => 0.5,
    };
    Point::new((p.x / step).round() * step, (p.y / step).round() * step)
}

#[cfg(test)]
mod tests {
    use mapsloth_domain::{
        geometry::Transform,
        id::{LayerId, SceneId},
        scene::{ContentHash, Grid, Layer, LayerKind},
    };

    use super::*;
    use crate::ports::NoAssets;

    fn scene(objects: &[(u128, f64, f64)]) -> Scene {
        let mut s = Scene::new(
            SceneId(1),
            "t",
            Grid::default(),
            Point::new(40.0, 30.0),
            vec![Layer::new(LayerId(1), "Objects", LayerKind::Objects)],
        );
        for &(id, x, y) in objects {
            s.objects.push(PlacedObject {
                id: ObjectId(id),
                layer: LayerId(1),
                asset: ContentHash::parse(&format!("sha256-{id:064x}")).unwrap(),
                transform: Transform::at(Point::new(x, y)),
                appearance: Default::default(),
                clip: None,
                opaque: Default::default(),
            });
        }
        s
    }

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Rect {
        Rect::spanning(Point::new(x0, y0), Point::new(x1, y1))
    }

    fn settings(mode: SnapMode, objects: bool) -> SnapSettings {
        SnapSettings {
            mode,
            objects,
            threshold: 0.3,
        }
    }

    fn close(a: Point, b: Point) -> bool {
        (a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9
    }

    #[test]
    fn cells_align_edges_with_cell_lines() {
        let s = scene(&[]);
        let r = snap(
            &s,
            &NoAssets,
            &[],
            rect(2.3, 4.8, 4.3, 5.8),
            settings(SnapMode::Cells, false),
        );
        assert!(close(r.delta, Point::new(-0.3, 0.2)), "{:?}", r.delta);
        assert!(r.guides.is_empty());
    }

    #[test]
    fn new_assets_go_where_they_are_put_unless_ctrl_snaps_them() {
        let half = settings(SnapMode::HalfCells, true);
        assert_eq!(for_placing(half, false).mode, SnapMode::Off);
        assert!(for_placing(half, false).objects, "objects attract as set");
        assert_eq!(for_placing(half, true).mode, SnapMode::HalfCells);
        let off = settings(SnapMode::Off, false);
        assert_eq!(for_placing(off, true).mode, SnapMode::Cells);
    }

    #[test]
    fn centers_put_the_center_on_half_cells() {
        let s = scene(&[]);
        let r = snap(
            &s,
            &NoAssets,
            &[],
            rect(2.0, 2.0, 3.2, 3.2),
            settings(SnapMode::Centers, false),
        );
        assert!(close(r.delta, Point::new(-0.1, -0.1)), "{:?}", r.delta);
    }

    #[test]
    fn off_leaves_the_position() {
        let s = scene(&[]);
        let r = snap(
            &s,
            &NoAssets,
            &[],
            rect(2.3, 4.8, 3.3, 5.8),
            settings(SnapMode::Off, false),
        );
        assert_eq!(r.delta, Point::default());
    }

    #[test]
    fn nearby_object_edges_win_over_the_grid() {
        // Object 1 covers 4.5..5.5 (placeholder size 1).
        let s = scene(&[(1, 5.0, 5.0)]);
        let r = snap(
            &s,
            &NoAssets,
            &[],
            rect(5.6, 4.6, 6.6, 5.6),
            settings(SnapMode::Cells, true),
        );
        assert!(
            (r.delta.x + 0.1).abs() < 1e-9,
            "left edge onto its right edge"
        );
        assert!(r.guides.contains(&Guide::Vertical(5.5)));
    }

    #[test]
    fn moving_objects_are_no_targets() {
        let s = scene(&[(1, 5.0, 5.0)]);
        let r = snap(
            &s,
            &NoAssets,
            &[ObjectId(1)],
            rect(5.6, 4.6, 6.6, 5.6),
            settings(SnapMode::Off, true),
        );
        assert_eq!(r.delta, Point::default());
    }

    #[test]
    fn far_objects_do_not_attract() {
        let s = scene(&[(1, 20.0, 20.0)]);
        let r = snap(
            &s,
            &NoAssets,
            &[],
            rect(5.6, 4.6, 6.6, 5.6),
            settings(SnapMode::Off, true),
        );
        assert_eq!(r.delta, Point::default());
    }

    #[test]
    fn bounds_cover_rotated_objects() {
        let mut s = scene(&[(1, 5.0, 5.0)]);
        s.objects[0].transform.rotation = 45.0;
        let b = bounds(&s, &NoAssets, &[ObjectId(1)]).unwrap();
        let half = 2f64.sqrt() / 2.0;
        assert!((b.max.x - (5.0 + half)).abs() < 1e-9);
        assert!(bounds(&s, &NoAssets, &[ObjectId(9)]).is_none());
    }

    #[test]
    fn hex_grids_snap_centers_to_hex_centers() {
        let mut s = scene(&[]);
        s.grid.kind = GridKind::HexRow;
        let r = snap(
            &s,
            &NoAssets,
            &[],
            rect(0.2, 0.5, 1.2, 1.5),
            settings(SnapMode::Cells, false),
        );
        let center = Point::new(0.7 + r.delta.x, 1.0 + r.delta.y);
        assert!((center.x - 0.5).abs() < 1e-9 && (center.y - hex::ROW_STEP).abs() < 1e-9);
        assert_eq!(
            snap_point_on(GridKind::None, Point::new(0.3, 0.3), SnapMode::Cells),
            Point::new(0.3, 0.3)
        );
    }

    #[test]
    fn snap_point_rounds_to_the_mode_step() {
        let p = Point::new(2.3, 2.8);
        assert_eq!(snap_point(p, SnapMode::Cells), Point::new(2.0, 3.0));
        assert_eq!(snap_point(p, SnapMode::HalfCells), Point::new(2.5, 3.0));
        assert_eq!(snap_point(p, SnapMode::Off), p);
    }
}
