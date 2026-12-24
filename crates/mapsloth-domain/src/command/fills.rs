//! Floor fills.

use super::*;

/// Adds a floor fill, on top of the fills or at a given position.
#[derive(Debug, Clone, PartialEq)]
pub struct AddFillCommand {
    /// The fill to add (its id must be new).
    pub fill: Fill,
    /// Position in draw order; `None` = on top.
    pub at: Option<usize>,
}

impl Command for AddFillCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        // Any layer holds fills (ADR-0043).
        scene
            .layer(self.fill.layer)
            .ok_or(CommandError::UnknownLayer(self.fill.layer))?;
        check_unlocked(scene, self.fill.layer)?;
        if scene.fill(self.fill.id).is_some() {
            return Err(CommandError::DuplicateFill(self.fill.id));
        }
        if self.fill.polygon.len() < 3 {
            return Err(CommandError::DegenerateFill(self.fill.id));
        }
        let index = self.at.unwrap_or(scene.fills.len()).min(scene.fills.len());
        scene.fills.insert(index, self.fill.clone());
        Ok(Box::new(RemoveFillCommand { id: self.fill.id }))
    }

    fn label(&self) -> &'static str {
        "add fill"
    }
}

/// Removes a floor fill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoveFillCommand {
    /// The fill to remove.
    pub id: FillId,
}

impl Command for RemoveFillCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let index = scene
            .fills
            .iter()
            .position(|f| f.id == self.id)
            .ok_or(CommandError::UnknownFill(self.id))?;
        check_unlocked(scene, scene.fills[index].layer)?;
        let fill = scene.fills.remove(index);
        Ok(Box::new(AddFillCommand {
            fill,
            at: Some(index),
        }))
    }

    fn label(&self) -> &'static str {
        "remove fill"
    }
}

/// Replaces a floor fill (same id): outline, texture, scale or tint.
#[derive(Debug, Clone, PartialEq)]
pub struct SetFillCommand {
    /// The fill's new state.
    pub fill: Fill,
}

impl Command for SetFillCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        if self.fill.polygon.len() < 3 {
            return Err(CommandError::DegenerateFill(self.fill.id));
        }
        scene
            .layer(self.fill.layer)
            .ok_or(CommandError::UnknownLayer(self.fill.layer))?;
        check_unlocked(scene, self.fill.layer)?;
        let index = scene
            .fills
            .iter()
            .position(|f| f.id == self.fill.id)
            .ok_or(CommandError::UnknownFill(self.fill.id))?;
        check_unlocked(scene, scene.fills[index].layer)?;
        let previous = std::mem::replace(&mut scene.fills[index], self.fill.clone());
        Ok(Box::new(SetFillCommand { fill: previous }))
    }

    fn label(&self) -> &'static str {
        "edit fill"
    }
}
