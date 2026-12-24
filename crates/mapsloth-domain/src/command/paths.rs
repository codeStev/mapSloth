//! Paths (roads, trails).

use super::*;

fn check_path(path: &Path) -> Result<(), CommandError> {
    if path.points.len() < 2 || path.width <= 0.0 {
        return Err(CommandError::DegeneratePath(path.id));
    }
    Ok(())
}

/// Adds a path, on top of the others or at a given position.
#[derive(Debug, Clone, PartialEq)]
pub struct AddPathCommand {
    /// The path to add (its id must be new).
    pub path: Path,
    /// Position in draw order; `None` = on top.
    pub at: Option<usize>,
}

impl Command for AddPathCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        if scene.path(self.path.id).is_some() {
            return Err(CommandError::DuplicatePath(self.path.id));
        }
        check_path(&self.path)?;
        check_target(scene, self.path.layer)?;
        let index = self.at.unwrap_or(scene.paths.len()).min(scene.paths.len());
        scene.paths.insert(index, self.path.clone());
        Ok(Box::new(RemovePathCommand { id: self.path.id }))
    }

    fn label(&self) -> &'static str {
        "add path"
    }
}

/// Removes a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemovePathCommand {
    /// The path to remove.
    pub id: PathId,
}

impl Command for RemovePathCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let index = scene
            .paths
            .iter()
            .position(|p| p.id == self.id)
            .ok_or(CommandError::UnknownPath(self.id))?;
        check_target(scene, scene.paths[index].layer)?;
        let path = scene.paths.remove(index);
        Ok(Box::new(AddPathCommand {
            path,
            at: Some(index),
        }))
    }

    fn label(&self) -> &'static str {
        "remove path"
    }
}

/// Replaces a path (same id): points, width, texture, options.
#[derive(Debug, Clone, PartialEq)]
pub struct SetPathCommand {
    /// The path's new state.
    pub path: Path,
}

impl Command for SetPathCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        check_path(&self.path)?;
        check_target(scene, self.path.layer)?;
        let index = scene
            .paths
            .iter()
            .position(|p| p.id == self.path.id)
            .ok_or(CommandError::UnknownPath(self.path.id))?;
        check_target(scene, scene.paths[index].layer)?;
        let previous = std::mem::replace(&mut scene.paths[index], self.path.clone());
        Ok(Box::new(SetPathCommand { path: previous }))
    }

    fn label(&self) -> &'static str {
        "edit path"
    }
}
