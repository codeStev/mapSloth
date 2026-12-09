//! The map itself: grid, darkness, size.

use super::*;
use crate::{geometry::Rect, portal::Target, scene::GridKind};

/// Changes the grid (kind, cell size, unit).
#[derive(Debug, Clone, PartialEq)]
pub struct SetGridCommand {
    /// The new grid.
    pub grid: Grid,
}

impl Command for SetGridCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let previous = std::mem::replace(&mut scene.grid, self.grid.clone());
        Ok(Box::new(SetGridCommand { grid: previous }))
    }

    fn label(&self) -> &'static str {
        "change grid"
    }
}

/// Sets how dark the map is without its lights (0 = day, 1 = night).
#[derive(Debug, Clone, PartialEq)]
pub struct SetDarknessCommand {
    /// The new darkness, clamped to 0..=1.
    pub darkness: f64,
}

impl Command for SetDarknessCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let darkness = if self.darkness.is_finite() {
            self.darkness.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let previous = std::mem::replace(&mut scene.darkness, darkness);
        Ok(Box::new(SetDarknessCommand { darkness: previous }))
    }

    fn label(&self) -> &'static str {
        "change darkness"
    }
}

/// Renames the map (the scene name VTT exports use).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenameMapCommand {
    /// The new name.
    pub name: String,
}

impl Command for RenameMapCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let previous = std::mem::replace(&mut scene.name, self.name.clone());
        Ok(Box::new(RenameMapCommand { name: previous }))
    }

    fn label(&self) -> &'static str {
        "rename the map"
    }
}

/// Largest map side, in cells.
pub const MAX_MAP_CELLS: f64 = 1000.0;

/// Changes the map size (in cells), keeping the top-left corner. Every
/// level's terrain and layer paint is cropped or extended (paint with
/// transparency); undo restores them exactly.
#[derive(Debug, Clone, PartialEq)]
pub struct ResizeMapCommand {
    /// The new size in cells.
    pub size: Point,
    /// How far all content moves, in whole cells (right and down
    /// positive): cells added at the left or top move it right or down,
    /// cells removed there move it back. Zero: the map grows or shrinks at
    /// the right and bottom.
    pub offset: Point,
    /// Terrain and paint of every level (current first, then
    /// `other_levels`) to put back instead of resizing (used by undo).
    pub restore: Option<Vec<(Option<Terrain>, Vec<Paint>)>>,
}

impl ResizeMapCommand {
    /// Resizes the map to `size` cells, growing or shrinking at the right
    /// and bottom.
    pub fn to(size: Point) -> Self {
        Self {
            size,
            offset: Point::default(),
            restore: None,
        }
    }

    /// Resizes the map to `size` cells and moves all content by `offset`
    /// cells (e.g. `(3, 0)` after adding three columns at the left).
    pub fn shifted(size: Point, offset: Point) -> Self {
        Self {
            size,
            offset,
            restore: None,
        }
    }
}

/// The offset in whole cells, if it keeps content on `grid`'s cells.
fn whole_cells(offset: Point, grid: GridKind) -> Option<(i64, i64)> {
    let whole = |v: f64| {
        (v.is_finite() && v.fract() == 0.0 && v.abs() <= MAX_MAP_CELLS).then_some(v as i64)
    };
    let (dx, dy) = (whole(offset.x)?, whole(offset.y)?);
    // Hex rows stagger every other row (hex columns every other column):
    // an odd shift would put content between the hexes.
    let even = match grid {
        GridKind::HexRow => dy % 2 == 0,
        GridKind::HexColumn => dx % 2 == 0,
        GridKind::Square | GridKind::None => true,
    };
    even.then_some((dx, dy))
}

/// Moves everything on every level of `scene` by `by` (grid units).
fn shift_content(scene: &mut Scene, by: Point) {
    if by == Point::default() {
        return;
    }
    let mv = |p: &mut Point| *p = Point::new(p.x + by.x, p.y + by.y);
    let mv_rect = |r: &mut Rect| {
        mv(&mut r.min);
        mv(&mut r.max);
    };
    // Each level's own art.
    fn art(
        objects: &mut [PlacedObject],
        fills: &mut [Fill],
        fluids: &mut [Fluid],
        paths: &mut [Path],
        mv: &dyn Fn(&mut Point),
    ) {
        objects
            .iter_mut()
            .for_each(|o| mv(&mut o.transform.position));
        fills
            .iter_mut()
            .for_each(|f| f.polygon.iter_mut().for_each(mv));
        for fluid in fluids {
            fluid.polygon.iter_mut().for_each(mv);
            fluid.holes.iter_mut().flatten().for_each(mv);
        }
        paths
            .iter_mut()
            .for_each(|p| p.points.iter_mut().for_each(mv));
    }
    art(
        &mut scene.objects,
        &mut scene.fills,
        &mut scene.fluids,
        &mut scene.paths,
        &mv,
    );
    for level in &mut scene.other_levels {
        art(
            &mut level.objects,
            &mut level.fills,
            &mut level.fluids,
            &mut level.paths,
            &mv,
        );
    }
    // Map-wide elements (ADR-0032); doors sit on their walls.
    scene
        .walls
        .iter_mut()
        .for_each(|w| w.points.iter_mut().for_each(mv));
    scene.lights.iter_mut().for_each(|l| mv(&mut l.position));
    scene.notes.iter_mut().for_each(|n| mv(&mut n.position));
    for portal in &mut scene.portals {
        mv_rect(&mut portal.anchor.rect);
        if let Target::Here(anchor) = &mut portal.target {
            mv_rect(&mut anchor.rect);
        }
    }
}

impl Command for ResizeMapCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let valid = |v: f64| v.is_finite() && (1.0..=MAX_MAP_CELLS).contains(&v);
        if !valid(self.size.x) || !valid(self.size.y) {
            return Err(CommandError::InvalidMapSize);
        }
        let shift =
            whole_cells(self.offset, scene.grid.kind).ok_or(CommandError::InvalidMapShift)?;
        let terrains: Vec<(&mut Option<Terrain>, &mut Vec<Paint>)> =
            std::iter::once((&mut scene.terrain, &mut scene.paints))
                .chain(
                    scene
                        .other_levels
                        .iter_mut()
                        .map(|l| (&mut l.terrain, &mut l.paints)),
                )
                .collect();
        if let Some(restore) = &self.restore
            && restore.len() != terrains.len()
        {
            return Err(CommandError::InvalidMapSize);
        }
        let mut previous = Vec::with_capacity(terrains.len());
        for (i, (terrain, paints)) in terrains.into_iter().enumerate() {
            let next = match &self.restore {
                Some(restore) => restore[i].clone(),
                None => (
                    terrain.as_ref().map(|t| t.reframed(self.size, shift, true)),
                    paints
                        .iter()
                        .map(|p| Paint {
                            terrain: p.terrain.reframed(self.size, shift, false),
                            ..p.clone()
                        })
                        .collect(),
                ),
            };
            previous.push((
                std::mem::replace(terrain, next.0),
                std::mem::replace(paints, next.1),
            ));
        }
        shift_content(scene, self.offset);
        let size = std::mem::replace(&mut scene.size, self.size);
        Ok(Box::new(ResizeMapCommand {
            size,
            offset: Point::new(-self.offset.x, -self.offset.y),
            restore: Some(previous),
        }))
    }

    fn label(&self) -> &'static str {
        "resize map"
    }
}
