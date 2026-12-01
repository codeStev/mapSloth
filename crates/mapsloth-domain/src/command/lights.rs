//! Lights.

use super::*;

/// Adds a light, after the others or at a given position.
#[derive(Debug, Clone, PartialEq)]
pub struct AddLightCommand {
    /// The light to add (its id must be new).
    pub light: Light,
    /// Position in the light list; `None` = last.
    pub at: Option<usize>,
}

impl Command for AddLightCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        if scene.light(self.light.id).is_some() {
            return Err(CommandError::DuplicateLight(self.light.id));
        }
        let index = self
            .at
            .unwrap_or(scene.lights.len())
            .min(scene.lights.len());
        scene.lights.insert(index, self.light.clone());
        Ok(Box::new(RemoveLightCommand { id: self.light.id }))
    }

    fn label(&self) -> &'static str {
        "add light"
    }
}

/// Removes a light.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoveLightCommand {
    /// The light to remove.
    pub id: LightId,
}

impl Command for RemoveLightCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let index = scene
            .lights
            .iter()
            .position(|l| l.id == self.id)
            .ok_or(CommandError::UnknownLight(self.id))?;
        let light = scene.lights.remove(index);
        Ok(Box::new(AddLightCommand {
            light,
            at: Some(index),
        }))
    }

    fn label(&self) -> &'static str {
        "remove light"
    }
}

/// Replaces a light (same id): position, radii, color, on/off.
#[derive(Debug, Clone, PartialEq)]
pub struct SetLightCommand {
    /// The light's new state.
    pub light: Light,
}

impl Command for SetLightCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let light = scene
            .lights
            .iter_mut()
            .find(|l| l.id == self.light.id)
            .ok_or(CommandError::UnknownLight(self.light.id))?;
        let previous = std::mem::replace(light, self.light.clone());
        Ok(Box::new(SetLightCommand { light: previous }))
    }

    fn label(&self) -> &'static str {
        "edit light"
    }
}
