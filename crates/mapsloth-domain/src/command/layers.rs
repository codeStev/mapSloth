//! Layers of a level.

use super::*;

/// Changes a layer's name, visibility, opacity or lock (same id and kind).
#[derive(Debug, Clone, PartialEq)]
pub struct SetLayerCommand {
    /// The layer's new state.
    pub layer: Layer,
}

impl Command for SetLayerCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let layer = scene
            .layers
            .iter_mut()
            .find(|l| l.id == self.layer.id)
            .ok_or(CommandError::UnknownLayer(self.layer.id))?;
        let previous = std::mem::replace(layer, self.layer.clone());
        Ok(Box::new(SetLayerCommand { layer: previous }))
    }

    fn label(&self) -> &'static str {
        "change layer"
    }
}

/// Adds a layer at a position in the draw order (bottom = 0).
#[derive(Debug, Clone, PartialEq)]
pub struct AddLayerCommand {
    /// The layer (its id must be new).
    pub layer: Layer,
    /// Its position; past the end = on top.
    pub at: usize,
}

impl Command for AddLayerCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        if scene.layer(self.layer.id).is_some() {
            return Err(CommandError::DuplicateLayer(self.layer.id));
        }
        let at = self.at.min(scene.layers.len());
        scene.layers.insert(at, self.layer.clone());
        Ok(Box::new(RemoveLayerCommand { id: self.layer.id }))
    }

    fn label(&self) -> &'static str {
        "add layer"
    }
}

/// Removes an empty layer (move its objects, fills, paths and liquids off it and remove
/// its paint first); the last layer stays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoveLayerCommand {
    /// The layer.
    pub id: LayerId,
}

impl Command for RemoveLayerCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let at = scene
            .layers
            .iter()
            .position(|l| l.id == self.id)
            .ok_or(CommandError::UnknownLayer(self.id))?;
        check_unlocked(scene, self.id)?;
        let used = scene.objects.iter().any(|o| o.layer == self.id)
            || scene.fills.iter().any(|f| f.layer == self.id)
            || scene.paths_on(Some(self.id)).next().is_some()
            || scene.fluids_on(Some(self.id)).next().is_some()
            || scene.paints_on(self.id).next().is_some();
        if used || scene.layers.len() < 2 {
            return Err(CommandError::LayerInUse(self.id));
        }
        let layer = scene.layers.remove(at);
        Ok(Box::new(AddLayerCommand { layer, at }))
    }

    fn label(&self) -> &'static str {
        "remove layer"
    }
}

/// Moves a layer to another position in the draw order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveLayerCommand {
    /// The layer.
    pub id: LayerId,
    /// Its new position (bottom = 0), clamped to the layers.
    pub to: usize,
}

impl Command for MoveLayerCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let from = scene
            .layers
            .iter()
            .position(|l| l.id == self.id)
            .ok_or(CommandError::UnknownLayer(self.id))?;
        let layer = scene.layers.remove(from);
        let to = self.to.min(scene.layers.len());
        scene.layers.insert(to, layer);
        Ok(Box::new(MoveLayerCommand {
            id: self.id,
            to: from,
        }))
    }

    fn label(&self) -> &'static str {
        "move layer"
    }
}
