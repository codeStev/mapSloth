//! Portals.

use super::*;

/// Adds a portal.
#[derive(Debug, Clone, PartialEq)]
pub struct AddPortalCommand {
    /// The portal to add (its id must be new).
    pub portal: Portal,
    /// Position in the list; `None` = last.
    pub at: Option<usize>,
}

impl Command for AddPortalCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        if scene.portal(self.portal.id).is_some() {
            return Err(CommandError::DuplicatePortal(self.portal.id));
        }
        let index = self
            .at
            .unwrap_or(scene.portals.len())
            .min(scene.portals.len());
        scene.portals.insert(index, self.portal.clone());
        Ok(Box::new(RemovePortalCommand { id: self.portal.id }))
    }

    fn label(&self) -> &'static str {
        "add portal"
    }
}

/// Removes a portal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemovePortalCommand {
    /// The portal to remove.
    pub id: PortalId,
}

impl Command for RemovePortalCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let index = scene
            .portals
            .iter()
            .position(|p| p.id == self.id)
            .ok_or(CommandError::UnknownPortal(self.id))?;
        let portal = scene.portals.remove(index);
        Ok(Box::new(AddPortalCommand {
            portal,
            at: Some(index),
        }))
    }

    fn label(&self) -> &'static str {
        "remove portal"
    }
}

/// Replaces a portal (same id).
#[derive(Debug, Clone, PartialEq)]
pub struct SetPortalCommand {
    /// The portal's new state.
    pub portal: Portal,
}

impl Command for SetPortalCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let portal = scene
            .portals
            .iter_mut()
            .find(|p| p.id == self.portal.id)
            .ok_or(CommandError::UnknownPortal(self.portal.id))?;
        let previous = std::mem::replace(portal, self.portal.clone());
        Ok(Box::new(SetPortalCommand { portal: previous }))
    }

    fn label(&self) -> &'static str {
        "edit portal"
    }
}
