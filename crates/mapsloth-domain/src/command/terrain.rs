//! Painted ground: terrain slots and weights, liquids.

use super::*;

/// [`check_unlocked`] for the layer a paint sheet is on; the ground is on none.
fn check_surface(scene: &Scene, surface: Surface) -> Result<(), CommandError> {
    let Surface::Paint(id) = surface else {
        return Ok(());
    };
    match scene.paints.iter().find(|p| p.id == id) {
        Some(p) => check_unlocked(scene, p.layer),
        None => Ok(()),
    }
}

/// Replaces the whole terrain (create, remove, change slots) or a paint
/// sheet's splat map (change slots; sheets come and go with
/// [`SetPaintCommand`]).
#[derive(Debug, Clone, PartialEq)]
pub struct SetTerrainCommand {
    /// The ground terrain or a paint sheet.
    pub surface: Surface,
    /// The new terrain; `None` removes the ground terrain.
    pub terrain: Option<Terrain>,
}

impl Command for SetTerrainCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        check_surface(scene, self.surface)?;
        let previous = match (self.surface, &self.terrain) {
            (Surface::Ground, _) => std::mem::replace(&mut scene.terrain, self.terrain.clone()),
            (Surface::Paint(_), Some(terrain)) => {
                let sheet = scene
                    .surface_mut(self.surface)
                    .ok_or(CommandError::TerrainMismatch)?;
                Some(std::mem::replace(sheet, terrain.clone()))
            }
            (Surface::Paint(_), None) => return Err(CommandError::TerrainMismatch),
        };
        Ok(Box::new(SetTerrainCommand {
            surface: self.surface,
            terrain: previous,
        }))
    }

    fn label(&self) -> &'static str {
        "change terrain"
    }
}

/// Adds, replaces (e.g. moves in the object order) or removes paint sheet
/// `id`; a new sheet goes after the others.
#[derive(Debug, Clone, PartialEq)]
pub struct SetPaintCommand {
    /// The sheet.
    pub id: PaintId,
    /// What it becomes; `None` removes it.
    pub paint: Option<Paint>,
    /// Where it goes among the sheets (undo puts it back there).
    pub at: Option<usize>,
}

impl Command for SetPaintCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        check_surface(scene, Surface::Paint(self.id))?;
        if let Some(p) = &self.paint {
            if p.id != self.id {
                return Err(CommandError::TerrainMismatch);
            }
            if scene.layer(p.layer).is_none() {
                return Err(CommandError::UnknownLayer(p.layer));
            }
            check_unlocked(scene, p.layer)?;
        }
        let index = scene.paints.iter().position(|p| p.id == self.id);
        let previous = index.map(|i| scene.paints.remove(i));
        if previous.is_none() && self.paint.is_none() {
            return Err(CommandError::TerrainMismatch);
        }
        if let Some(p) = &self.paint {
            let at = index
                .or(self.at)
                .unwrap_or(scene.paints.len())
                .min(scene.paints.len());
            scene.paints.insert(at, p.clone());
        }
        Ok(Box::new(SetPaintCommand {
            id: self.id,
            paint: previous,
            at: index,
        }))
    }

    fn label(&self) -> &'static str {
        "change paint"
    }
}

/// Sets the texture (and scale) of one terrain slot.
#[derive(Debug, Clone, PartialEq)]
pub struct SetTerrainSlotCommand {
    /// The ground terrain or a paint sheet.
    pub surface: Surface,
    /// Slot index (an existing slot).
    pub slot: usize,
    /// Texture (`None` = unused).
    pub texture: Option<ContentHash>,
    /// Texture scale.
    pub scale: f64,
    /// Plain colour, painted where there is no texture.
    pub color: Option<Color>,
}

impl Command for SetTerrainSlotCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        check_surface(scene, self.surface)?;
        let terrain = scene
            .surface_mut(self.surface)
            .filter(|t| self.slot < t.slot_count())
            .ok_or(CommandError::TerrainMismatch)?;
        let previous = SetTerrainSlotCommand {
            surface: self.surface,
            slot: self.slot,
            texture: terrain.slots[self.slot].clone(),
            scale: terrain.scales[self.slot],
            color: terrain.colors[self.slot],
        };
        terrain.slots[self.slot] = self.texture.clone();
        terrain.scales[self.slot] = self.scale;
        terrain.colors[self.slot] = self.color;
        Ok(Box::new(previous))
    }

    fn label(&self) -> &'static str {
        "change terrain texture"
    }
}

/// Writes a block of terrain weights (a brush stroke).
#[derive(Debug, Clone, PartialEq)]
pub struct PaintTerrainCommand {
    /// The ground terrain or a paint sheet.
    pub surface: Surface,
    /// The weights to write.
    pub patch: WeightPatch,
}

impl Command for PaintTerrainCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        check_surface(scene, self.surface)?;
        let terrain = scene
            .surface_mut(self.surface)
            .filter(|t| self.patch.fits(t))
            .ok_or(CommandError::TerrainMismatch)?;
        let previous = self.patch.read_from(terrain);
        self.patch.write_to(terrain);
        Ok(Box::new(PaintTerrainCommand {
            surface: self.surface,
            patch: previous,
        }))
    }

    fn label(&self) -> &'static str {
        "paint terrain"
    }
}

/// Replaces all fluid areas (a liquid brush dab re-contours them).
#[derive(Debug, Clone, PartialEq)]
pub struct SetFluidsCommand {
    /// The new fluid areas.
    pub fluids: Vec<Fluid>,
}

impl Command for SetFluidsCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        for f in &self.fluids {
            if let Some(id) = f.layer.filter(|id| scene.layer(*id).is_none()) {
                return Err(CommandError::UnknownLayer(id));
            }
        }
        for l in scene.layers.iter().filter(|l| l.locked) {
            let new = self.fluids.iter().filter(|f| f.layer == Some(l.id));
            if !scene.fluids_on(Some(l.id)).eq(new) {
                return Err(CommandError::LayerLocked(l.name.clone()));
            }
        }
        let previous = std::mem::replace(&mut scene.fluids, self.fluids.clone());
        Ok(Box::new(SetFluidsCommand { fluids: previous }))
    }

    fn label(&self) -> &'static str {
        "paint liquid"
    }
}
