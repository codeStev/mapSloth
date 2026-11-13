//! The map itself: grid, darkness, size.

use super::*;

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

/// Largest map side, in cells.
pub const MAX_MAP_CELLS: f64 = 1000.0;

/// Changes the map size (in cells), keeping the top-left corner. Every
/// level's terrain and layer paint is cropped or extended (paint with
/// transparency); undo restores them exactly.
#[derive(Debug, Clone, PartialEq)]
pub struct ResizeMapCommand {
    /// The new size in cells.
    pub size: Point,
    /// Terrain and paint of every level (current first, then
    /// `other_levels`) to put back instead of resizing (used by undo).
    pub restore: Option<Vec<(Option<Terrain>, Vec<Paint>)>>,
}

impl ResizeMapCommand {
    /// Resizes the map to `size` cells.
    pub fn to(size: Point) -> Self {
        Self {
            size,
            restore: None,
        }
    }
}

impl Command for ResizeMapCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let valid = |v: f64| v.is_finite() && (1.0..=MAX_MAP_CELLS).contains(&v);
        if !valid(self.size.x) || !valid(self.size.y) {
            return Err(CommandError::InvalidMapSize);
        }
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
                    terrain.as_ref().map(|t| t.resized(self.size)),
                    paints
                        .iter()
                        .map(|p| Paint {
                            layer: p.layer,
                            terrain: p.terrain.resized_transparent(self.size),
                        })
                        .collect(),
                ),
            };
            previous.push((
                std::mem::replace(terrain, next.0),
                std::mem::replace(paints, next.1),
            ));
        }
        let size = std::mem::replace(&mut scene.size, self.size);
        Ok(Box::new(ResizeMapCommand {
            size,
            restore: Some(previous),
        }))
    }

    fn label(&self) -> &'static str {
        "resize map"
    }
}
