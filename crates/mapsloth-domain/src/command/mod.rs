//! Invertible scene mutations (ADR-0006).
//!
//! [`Command::apply`] returns the command that reverts it. Undo applies that
//! inverse, which in turn returns the redo command, so undo and redo need no
//! extra code per command.

use std::fmt;

use crate::{
    color::{Appearance, Color},
    door::Door,
    fill::Fill,
    fluid::Fluid,
    geometry::{Point, Transform},
    id::{
        DoorId, FillId, LayerId, LevelId, LightId, NoteId, ObjectId, PaintId, PathId, PortalId,
        WallId,
    },
    level::{Level, LevelInfo},
    light::Light,
    note::Note,
    path::Path,
    portal::Portal,
    scene::{ContentHash, Grid, Layer, PlacedObject, Scene},
    terrain::{Paint, Surface, Terrain, WeightPatch},
    wall::Wall,
};

mod composite;
mod fills;
mod layers;
mod levels;
mod lights;
mod map;
mod notes;
mod objects;
mod paths;
mod portals;
mod terrain;
mod walls;

pub use composite::*;
pub use fills::*;
pub use layers::*;
pub use levels::*;
pub use lights::*;
pub use map::*;
pub use notes::*;
pub use objects::*;
pub use paths::*;
pub use portals::*;
pub use terrain::*;
pub use walls::*;

/// An invertible mutation of the scene. Every change to a scene goes through
/// a `Command` so it can be undone, redone and journaled.
///
/// Implementors are named `*Command` (`docs/architecture/naming.adl`).
pub trait Command: fmt::Debug + Send {
    /// Applies the change. On success returns the command that reverts it;
    /// on error the scene is unchanged.
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError>;

    /// Short user-facing description, e.g. for "Undo place object".
    fn label(&self) -> &'static str;
}

/// Why a command could not be applied. The scene is unchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandError {
    /// The referenced layer doesn't exist.
    UnknownLayer(LayerId),
    /// A layer with this id already exists.
    DuplicateLayer(LayerId),
    /// The layer still holds objects or fills, or is the last one.
    LayerInUse(LayerId),
    /// The layer (by name) is locked: what is on it can't change (ADR-0122).
    LayerLocked(String),
    /// The referenced object doesn't exist.
    UnknownObject(ObjectId),
    /// An object with this id already exists.
    DuplicateObject(ObjectId),
    /// The referenced fill doesn't exist.
    UnknownFill(FillId),
    /// A fill with this id already exists.
    DuplicateFill(FillId),
    /// A fill outline needs at least three points.
    DegenerateFill(FillId),
    /// The referenced wall doesn't exist.
    UnknownWall(WallId),
    /// A wall with this id already exists.
    DuplicateWall(WallId),
    /// A wall needs at least two points.
    DegenerateWall(WallId),
    /// The referenced door doesn't exist.
    UnknownDoor(DoorId),
    /// A door with this id already exists.
    DuplicateDoor(DoorId),
    /// The door's wall segment doesn't exist, or its span isn't within 0..=1.
    DoorOffWall(DoorId),
    /// The referenced light doesn't exist.
    UnknownLight(LightId),
    /// A light with this id already exists.
    DuplicateLight(LightId),
    /// The referenced note doesn't exist.
    UnknownNote(NoteId),
    /// A note with this id already exists.
    DuplicateNote(NoteId),
    /// The scene has no terrain, or the patch lies outside it.
    TerrainMismatch,
    /// The referenced path doesn't exist.
    UnknownPath(PathId),
    /// A path with this id already exists.
    DuplicatePath(PathId),
    /// A path needs at least two points and a positive width.
    DegeneratePath(PathId),
    /// The referenced portal doesn't exist.
    UnknownPortal(PortalId),
    /// A portal with this id already exists.
    DuplicatePortal(PortalId),
    /// The referenced level doesn't exist (or isn't where it's expected).
    UnknownLevel(LevelId),
    /// A level with this id already exists.
    DuplicateLevel(LevelId),
    /// The current level can't be removed; switch to another one first.
    CurrentLevel(LevelId),
    /// A level's height must be above 0 and its elevation a number.
    InvalidLevelHeight(LevelId),
    /// A map must be between 1 and [`MAX_MAP_CELLS`] cells along each side.
    InvalidMapSize,
    /// Map content moves only by whole cells, and on hex grids by an even
    /// number of rows (hex rows) or columns (hex columns), so it stays on
    /// the grid.
    InvalidMapShift,
}

/// Refuses a change to what is on `layer` while it is locked (ADR-0122).
/// Undo and redo pass: they walk back through the locking itself first.
fn check_unlocked(scene: &Scene, layer: LayerId) -> Result<(), CommandError> {
    match scene.layer(layer) {
        Some(l) if l.locked => Err(CommandError::LayerLocked(l.name.clone())),
        _ => Ok(()),
    }
}

/// Refuses to put something on `layer` if there is no such layer or it is
/// locked (`None`: the ground, always there).
fn check_target(scene: &Scene, layer: Option<LayerId>) -> Result<(), CommandError> {
    let Some(id) = layer else {
        return Ok(());
    };
    scene.layer(id).ok_or(CommandError::UnknownLayer(id))?;
    check_unlocked(scene, id)
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownLayer(id) => write!(f, "layer {:032x} doesn't exist", id.0),
            Self::DuplicateLayer(id) => write!(f, "layer {:032x} already exists", id.0),
            Self::LayerLocked(name) => write!(f, "the layer {name} is locked"),
            Self::LayerInUse(id) => {
                write!(
                    f,
                    "layer {:032x} still holds things or is the last one",
                    id.0
                )
            }
            Self::UnknownObject(id) => write!(f, "object {:032x} doesn't exist", id.0),
            Self::DuplicateObject(id) => write!(f, "object {:032x} already exists", id.0),
            Self::UnknownFill(id) => write!(f, "fill {:032x} doesn't exist", id.0),
            Self::DuplicateFill(id) => write!(f, "fill {:032x} already exists", id.0),
            Self::DegenerateFill(id) => write!(f, "fill {:032x} has fewer than 3 points", id.0),
            Self::UnknownWall(id) => write!(f, "wall {:032x} doesn't exist", id.0),
            Self::DuplicateWall(id) => write!(f, "wall {:032x} already exists", id.0),
            Self::DegenerateWall(id) => write!(f, "wall {:032x} has fewer than 2 points", id.0),
            Self::UnknownDoor(id) => write!(f, "door {:032x} doesn't exist", id.0),
            Self::DuplicateDoor(id) => write!(f, "door {:032x} already exists", id.0),
            Self::DoorOffWall(id) => write!(f, "door {:032x} isn't on a wall segment", id.0),
            Self::UnknownLight(id) => write!(f, "light {:032x} doesn't exist", id.0),
            Self::DuplicateLight(id) => write!(f, "light {:032x} already exists", id.0),
            Self::UnknownNote(id) => write!(f, "note {:032x} doesn't exist", id.0),
            Self::DuplicateNote(id) => write!(f, "note {:032x} already exists", id.0),
            Self::TerrainMismatch => write!(f, "the terrain doesn't match the edit"),
            Self::UnknownPath(id) => write!(f, "path {:032x} doesn't exist", id.0),
            Self::DuplicatePath(id) => write!(f, "path {:032x} already exists", id.0),
            Self::UnknownLevel(id) => write!(f, "level {:032x} doesn't exist", id.0),
            Self::DuplicateLevel(id) => write!(f, "level {:032x} already exists", id.0),
            Self::CurrentLevel(_) => write!(f, "the current level can't be removed"),
            Self::InvalidLevelHeight(_) => {
                write!(f, "a level's height must be above 0")
            }
            Self::InvalidMapSize => {
                write!(f, "a map must be 1 to {MAX_MAP_CELLS} cells wide and high")
            }
            Self::InvalidMapShift => write!(
                f,
                "map content moves by whole cells (on hex grids by two rows or columns)"
            ),
            Self::UnknownPortal(id) => write!(f, "portal {:032x} doesn't exist", id.0),
            Self::DuplicatePortal(id) => write!(f, "portal {:032x} already exists", id.0),
            Self::DegeneratePath(id) => {
                write!(f, "path {:032x} needs two points and a width", id.0)
            }
        }
    }
}

impl std::error::Error for CommandError {}

#[cfg(test)]
mod proptests;
#[cfg(test)]
mod tests;
