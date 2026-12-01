//! Levels: switching, adding, removing, renaming.

use super::*;

/// Makes another level the current one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwitchLevelCommand {
    /// The level to switch to.
    pub to: LevelId,
}

impl Command for SwitchLevelCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let from = scene.level.id;
        if from == self.to {
            return Ok(Box::new(self.clone()));
        }
        let index = scene
            .other_levels
            .iter()
            .position(|l| l.info.id == self.to)
            .ok_or(CommandError::UnknownLevel(self.to))?;
        // All levels are the others with the current one at `level_index`.
        let target_at = all_position(index, scene.level_index);
        let target = scene.other_levels.remove(index);
        let current = scene.take_current_level();
        let current_among_others = if scene.level_index > target_at {
            scene.level_index - 1
        } else {
            scene.level_index
        };
        scene.other_levels.insert(current_among_others, current);
        scene.put_current_level(target);
        scene.level_index = target_at;
        Ok(Box::new(SwitchLevelCommand { to: from }))
    }

    fn label(&self) -> &'static str {
        "switch level"
    }
}

/// Position among all levels of the level at `index` among the others,
/// with the current level at `current`.
fn all_position(index: usize, current: usize) -> usize {
    if index >= current { index + 1 } else { index }
}

/// Adds a level (not current) at a position among all levels.
#[derive(Debug, Clone, PartialEq)]
pub struct AddLevelCommand {
    /// The level to add (its id must be new).
    pub level: Level,
    /// Position among all levels, bottom first.
    pub at: usize,
}

impl Command for AddLevelCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let id = self.level.info.id;
        if scene.levels().iter().any(|l| l.id == id) {
            return Err(CommandError::DuplicateLevel(id));
        }
        let at = self.at.min(scene.other_levels.len() + 1);
        // Position among the others: the current level takes one slot.
        let among_others = if at > scene.level_index { at - 1 } else { at };
        scene.other_levels.insert(among_others, self.level.clone());
        if at <= scene.level_index {
            scene.level_index += 1;
        }
        Ok(Box::new(RemoveLevelCommand { id }))
    }

    fn label(&self) -> &'static str {
        "add level"
    }
}

/// Removes a level other than the current one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoveLevelCommand {
    /// The level to remove.
    pub id: LevelId,
}

impl Command for RemoveLevelCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        if scene.level.id == self.id {
            return Err(CommandError::CurrentLevel(self.id));
        }
        let index = scene
            .other_levels
            .iter()
            .position(|l| l.info.id == self.id)
            .ok_or(CommandError::UnknownLevel(self.id))?;
        let at = all_position(index, scene.level_index);
        let level = scene.other_levels.remove(index);
        if at < scene.level_index {
            scene.level_index -= 1;
        }
        Ok(Box::new(AddLevelCommand { level, at }))
    }

    fn label(&self) -> &'static str {
        "remove level"
    }
}

/// Renames a level or changes its elevation and height.
#[derive(Debug, Clone, PartialEq)]
pub struct SetLevelInfoCommand {
    /// The level's new name and heights (same id).
    pub info: LevelInfo,
}

impl Command for SetLevelInfoCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let LevelInfo {
            elevation, height, ..
        } = self.info;
        if !(elevation.is_finite() && height.is_finite() && height > 0.0) {
            return Err(CommandError::InvalidLevelHeight(self.info.id));
        }
        let slot = if scene.level.id == self.info.id {
            &mut scene.level
        } else {
            &mut scene
                .other_levels
                .iter_mut()
                .find(|l| l.info.id == self.info.id)
                .ok_or(CommandError::UnknownLevel(self.info.id))?
                .info
        };
        let previous = std::mem::replace(slot, self.info.clone());
        Ok(Box::new(SetLevelInfoCommand { info: previous }))
    }

    fn label(&self) -> &'static str {
        "change level"
    }
}
