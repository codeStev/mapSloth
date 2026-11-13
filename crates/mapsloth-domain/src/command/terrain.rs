//! Painted ground: terrain slots and weights, liquids.

use super::*;

/// Replaces the whole terrain (create, remove, change slots).
#[derive(Debug, Clone, PartialEq)]
pub struct SetTerrainCommand {
    /// The new terrain; `None` removes it.
    pub terrain: Option<Terrain>,
}

impl Command for SetTerrainCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let previous = std::mem::replace(&mut scene.terrain, self.terrain.clone());
        Ok(Box::new(SetTerrainCommand { terrain: previous }))
    }

    fn label(&self) -> &'static str {
        "change terrain"
    }
}

/// Sets the texture (and scale) of one terrain slot.
#[derive(Debug, Clone, PartialEq)]
pub struct SetTerrainSlotCommand {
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
        let terrain = scene
            .terrain
            .as_mut()
            .filter(|t| self.slot < t.slot_count())
            .ok_or(CommandError::TerrainMismatch)?;
        let previous = SetTerrainSlotCommand {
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
    /// The weights to write.
    pub patch: WeightPatch,
}

impl Command for PaintTerrainCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let terrain = scene
            .terrain
            .as_mut()
            .filter(|t| self.patch.fits(t))
            .ok_or(CommandError::TerrainMismatch)?;
        let previous = self.patch.read_from(terrain);
        self.patch.write_to(terrain);
        Ok(Box::new(PaintTerrainCommand { patch: previous }))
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
        let previous = std::mem::replace(&mut scene.fluids, self.fluids.clone());
        Ok(Box::new(SetFluidsCommand { fluids: previous }))
    }

    fn label(&self) -> &'static str {
        "paint liquid"
    }
}
