//! Walls and the doors in them.

use super::*;

/// Adds a wall, after the others or at a given position.
#[derive(Debug, Clone, PartialEq)]
pub struct AddWallCommand {
    /// The wall to add (its id must be new).
    pub wall: Wall,
    /// Position in the wall list; `None` = last.
    pub at: Option<usize>,
}

impl Command for AddWallCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        if scene.wall(self.wall.id).is_some() {
            return Err(CommandError::DuplicateWall(self.wall.id));
        }
        if self.wall.points.len() < 2 {
            return Err(CommandError::DegenerateWall(self.wall.id));
        }
        let index = self.at.unwrap_or(scene.walls.len()).min(scene.walls.len());
        scene.walls.insert(index, self.wall.clone());
        Ok(Box::new(RemoveWallCommand { id: self.wall.id }))
    }

    fn label(&self) -> &'static str {
        "add wall"
    }
}

/// Removes a wall.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoveWallCommand {
    /// The wall to remove.
    pub id: WallId,
}

impl Command for RemoveWallCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let index = scene
            .walls
            .iter()
            .position(|w| w.id == self.id)
            .ok_or(CommandError::UnknownWall(self.id))?;
        let wall = scene.walls.remove(index);
        Ok(Box::new(AddWallCommand {
            wall,
            at: Some(index),
        }))
    }

    fn label(&self) -> &'static str {
        "remove wall"
    }
}

/// Replaces a wall's points and blocking (same id).
#[derive(Debug, Clone, PartialEq)]
pub struct SetWallCommand {
    /// The wall's new state.
    pub wall: Wall,
}

impl Command for SetWallCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        if self.wall.points.len() < 2 {
            return Err(CommandError::DegenerateWall(self.wall.id));
        }
        let wall = scene
            .walls
            .iter_mut()
            .find(|w| w.id == self.wall.id)
            .ok_or(CommandError::UnknownWall(self.wall.id))?;
        let previous = std::mem::replace(wall, self.wall.clone());
        Ok(Box::new(SetWallCommand { wall: previous }))
    }

    fn label(&self) -> &'static str {
        "edit wall"
    }
}

/// Checks that `door` sits on an existing wall segment.
fn check_on_wall(scene: &Scene, door: &Door) -> Result<(), CommandError> {
    let wall = scene
        .wall(door.wall)
        .ok_or(CommandError::UnknownWall(door.wall))?;
    let (a, b) = door.span;
    let valid = door.segment + 1 < wall.points.len()
        && (0.0..=1.0).contains(&a)
        && (0.0..=1.0).contains(&b)
        && a < b;
    if valid {
        Ok(())
    } else {
        Err(CommandError::DoorOffWall(door.id))
    }
}

/// Adds a door, after the others or at a given position.
#[derive(Debug, Clone, PartialEq)]
pub struct AddDoorCommand {
    /// The door to add (its id must be new, its wall segment must exist).
    pub door: Door,
    /// Position in the door list; `None` = last.
    pub at: Option<usize>,
}

impl Command for AddDoorCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        if scene.door(self.door.id).is_some() {
            return Err(CommandError::DuplicateDoor(self.door.id));
        }
        check_on_wall(scene, &self.door)?;
        let index = self.at.unwrap_or(scene.doors.len()).min(scene.doors.len());
        scene.doors.insert(index, self.door.clone());
        Ok(Box::new(RemoveDoorCommand { id: self.door.id }))
    }

    fn label(&self) -> &'static str {
        "add door"
    }
}

/// Removes a door.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoveDoorCommand {
    /// The door to remove.
    pub id: DoorId,
}

impl Command for RemoveDoorCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let index = scene
            .doors
            .iter()
            .position(|d| d.id == self.id)
            .ok_or(CommandError::UnknownDoor(self.id))?;
        let door = scene.doors.remove(index);
        Ok(Box::new(AddDoorCommand {
            door,
            at: Some(index),
        }))
    }

    fn label(&self) -> &'static str {
        "remove door"
    }
}

/// Replaces a door (same id): kind, state, span or segment.
#[derive(Debug, Clone, PartialEq)]
pub struct SetDoorCommand {
    /// The door's new state.
    pub door: Door,
}

impl Command for SetDoorCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        check_on_wall(scene, &self.door)?;
        let door = scene
            .doors
            .iter_mut()
            .find(|d| d.id == self.door.id)
            .ok_or(CommandError::UnknownDoor(self.door.id))?;
        let previous = std::mem::replace(door, self.door.clone());
        Ok(Box::new(SetDoorCommand { door: previous }))
    }

    fn label(&self) -> &'static str {
        "edit door"
    }
}
