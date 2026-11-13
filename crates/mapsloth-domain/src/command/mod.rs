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
    id::{DoorId, FillId, LayerId, LevelId, LightId, NoteId, ObjectId, PathId, PortalId, WallId},
    level::{Level, LevelInfo},
    light::Light,
    note::Note,
    path::Path,
    portal::Portal,
    scene::{ContentHash, Grid, Layer, PlacedObject, Scene},
    terrain::{Terrain, WeightPatch},
    wall::Wall,
};

/// An invertible mutation of the scene. Every change to a scene goes through
/// a `Command` so it can be undone, redone and journaled.
///
/// Implementors are named `*Command` (`docs/architecture/naming.adl`).
pub trait Command: fmt::Debug {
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
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownLayer(id) => write!(f, "layer {:032x} doesn't exist", id.0),
            Self::DuplicateLayer(id) => write!(f, "layer {:032x} already exists", id.0),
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
            Self::UnknownPortal(id) => write!(f, "portal {:032x} doesn't exist", id.0),
            Self::DuplicatePortal(id) => write!(f, "portal {:032x} already exists", id.0),
            Self::DegeneratePath(id) => {
                write!(f, "path {:032x} needs two points and a width", id.0)
            }
        }
    }
}

impl std::error::Error for CommandError {}

/// Places an object, on top of the draw order or at a given position.
#[derive(Debug, Clone, PartialEq)]
pub struct PlaceObjectCommand {
    /// The object to place (its id must be new).
    pub object: PlacedObject,
    /// Position in draw order; `None` = on top.
    pub at: Option<usize>,
}

impl PlaceObjectCommand {
    /// Places `object` on top of all others.
    pub fn on_top(object: PlacedObject) -> Self {
        Self { object, at: None }
    }
}

impl Command for PlaceObjectCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        // Any layer holds objects (ADR-0043).
        scene
            .layer(self.object.layer)
            .ok_or(CommandError::UnknownLayer(self.object.layer))?;
        if scene.object(self.object.id).is_some() {
            return Err(CommandError::DuplicateObject(self.object.id));
        }
        let index = self
            .at
            .unwrap_or(scene.objects.len())
            .min(scene.objects.len());
        scene.objects.insert(index, self.object.clone());
        Ok(Box::new(RemoveObjectCommand { id: self.object.id }))
    }

    fn label(&self) -> &'static str {
        "place object"
    }
}

/// Removes an object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoveObjectCommand {
    /// The object to remove.
    pub id: ObjectId,
}

impl Command for RemoveObjectCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let index = scene
            .object_index(self.id)
            .ok_or(CommandError::UnknownObject(self.id))?;
        let object = scene.objects.remove(index);
        Ok(Box::new(PlaceObjectCommand {
            object,
            at: Some(index),
        }))
    }

    fn label(&self) -> &'static str {
        "remove object"
    }
}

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
        let fill = scene
            .fills
            .iter_mut()
            .find(|f| f.id == self.fill.id)
            .ok_or(CommandError::UnknownFill(self.fill.id))?;
        let previous = std::mem::replace(fill, self.fill.clone());
        Ok(Box::new(SetFillCommand { fill: previous }))
    }

    fn label(&self) -> &'static str {
        "edit fill"
    }
}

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

/// Adds a keyed note, after the others or at a given position.
#[derive(Debug, Clone, PartialEq)]
pub struct AddNoteCommand {
    /// The note to add (its id must be new).
    pub note: Note,
    /// Position in the note list; `None` = last.
    pub at: Option<usize>,
}

impl Command for AddNoteCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        if scene.note(self.note.id).is_some() {
            return Err(CommandError::DuplicateNote(self.note.id));
        }
        let index = self.at.unwrap_or(scene.notes.len()).min(scene.notes.len());
        scene.notes.insert(index, self.note.clone());
        Ok(Box::new(RemoveNoteCommand { id: self.note.id }))
    }

    fn label(&self) -> &'static str {
        "add note"
    }
}

/// Removes a keyed note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoveNoteCommand {
    /// The note to remove.
    pub id: NoteId,
}

impl Command for RemoveNoteCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let index = scene
            .notes
            .iter()
            .position(|n| n.id == self.id)
            .ok_or(CommandError::UnknownNote(self.id))?;
        let note = scene.notes.remove(index);
        Ok(Box::new(AddNoteCommand {
            note,
            at: Some(index),
        }))
    }

    fn label(&self) -> &'static str {
        "remove note"
    }
}

/// Replaces a keyed note (same id): key, position, texts.
#[derive(Debug, Clone, PartialEq)]
pub struct SetNoteCommand {
    /// The note's new state.
    pub note: Note,
}

impl Command for SetNoteCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let note = scene
            .notes
            .iter_mut()
            .find(|n| n.id == self.note.id)
            .ok_or(CommandError::UnknownNote(self.note.id))?;
        let previous = std::mem::replace(note, self.note.clone());
        Ok(Box::new(SetNoteCommand { note: previous }))
    }

    fn label(&self) -> &'static str {
        "edit note"
    }
}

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

/// Changes a layer's name, visibility or opacity (same id and kind).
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

/// Removes an empty layer (move its objects and fills off it first); the
/// last layer stays.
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
        let used = scene.objects.iter().any(|o| o.layer == self.id)
            || scene.fills.iter().any(|f| f.layer == self.id);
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
        let path = scene
            .paths
            .iter_mut()
            .find(|p| p.id == self.path.id)
            .ok_or(CommandError::UnknownPath(self.path.id))?;
        let previous = std::mem::replace(path, self.path.clone());
        Ok(Box::new(SetPathCommand { path: previous }))
    }

    fn label(&self) -> &'static str {
        "edit path"
    }
}

/// Changes the grid (kind, cell size, unit).
#[derive(Debug, Clone, PartialEq)]
pub struct SetGridCommand {
    /// The new grid.
    pub grid: Grid,
}

impl Command for SetGridCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let previous = std::mem::replace(&mut scene.grid, self.grid.clone());
        Ok(Box::new(SetGridCommand { grid: previous }))
    }

    fn label(&self) -> &'static str {
        "change grid"
    }
}

/// Sets how dark the map is without its lights (0 = day, 1 = night).
#[derive(Debug, Clone, PartialEq)]
pub struct SetDarknessCommand {
    /// The new darkness, clamped to 0..=1.
    pub darkness: f64,
}

impl Command for SetDarknessCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let darkness = if self.darkness.is_finite() {
            self.darkness.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let previous = std::mem::replace(&mut scene.darkness, darkness);
        Ok(Box::new(SetDarknessCommand { darkness: previous }))
    }

    fn label(&self) -> &'static str {
        "change darkness"
    }
}

/// Largest map side, in cells.
pub const MAX_MAP_CELLS: f64 = 1000.0;

/// Changes the map size (in cells), keeping the top-left corner. Every
/// level's terrain is cropped or extended; undo restores it exactly.
#[derive(Debug, Clone, PartialEq)]
pub struct ResizeMapCommand {
    /// The new size in cells.
    pub size: Point,
    /// Terrain of every level (current first, then `other_levels`) to put
    /// back instead of resizing (used by undo).
    pub restore: Option<Vec<Option<Terrain>>>,
}

impl ResizeMapCommand {
    /// Resizes the map to `size` cells.
    pub fn to(size: Point) -> Self {
        Self {
            size,
            restore: None,
        }
    }
}

impl Command for ResizeMapCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let valid = |v: f64| v.is_finite() && (1.0..=MAX_MAP_CELLS).contains(&v);
        if !valid(self.size.x) || !valid(self.size.y) {
            return Err(CommandError::InvalidMapSize);
        }
        let terrains: Vec<&mut Option<Terrain>> = std::iter::once(&mut scene.terrain)
            .chain(scene.other_levels.iter_mut().map(|l| &mut l.terrain))
            .collect();
        if let Some(restore) = &self.restore
            && restore.len() != terrains.len()
        {
            return Err(CommandError::InvalidMapSize);
        }
        let mut previous = Vec::with_capacity(terrains.len());
        for (i, terrain) in terrains.into_iter().enumerate() {
            let next = match &self.restore {
                Some(restore) => restore[i].clone(),
                None => terrain.as_ref().map(|t| t.resized(self.size)),
            };
            previous.push(std::mem::replace(terrain, next));
        }
        let size = std::mem::replace(&mut scene.size, self.size);
        Ok(Box::new(ResizeMapCommand {
            size,
            restore: Some(previous),
        }))
    }

    fn label(&self) -> &'static str {
        "resize map"
    }
}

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

/// Several commands as one step: applied in order, undone in reverse. If
/// one fails, the ones already applied are reverted and the scene is unchanged.
#[derive(Debug)]
pub struct CompositeCommand {
    /// What undo/redo shows, e.g. "move objects".
    pub label: &'static str,
    /// The commands, applied first to last.
    pub commands: Vec<Box<dyn Command>>,
}

impl Command for CompositeCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let mut inverses: Vec<Box<dyn Command>> = Vec::with_capacity(self.commands.len());
        for command in &self.commands {
            match command.apply(scene) {
                Ok(inverse) => inverses.push(inverse),
                Err(e) => {
                    for inverse in inverses.iter().rev() {
                        inverse
                            .apply(scene)
                            .expect("reverting a just-applied command");
                    }
                    return Err(e);
                }
            }
        }
        inverses.reverse();
        Ok(Box::new(CompositeCommand {
            label: self.label,
            commands: inverses,
        }))
    }

    fn label(&self) -> &'static str {
        self.label
    }
}

/// Changes an object's tint or recolor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetAppearanceCommand {
    /// The object to change.
    pub id: ObjectId,
    /// Its new appearance.
    pub appearance: Appearance,
}

impl Command for SetAppearanceCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let object = scene
            .objects
            .iter_mut()
            .find(|o| o.id == self.id)
            .ok_or(CommandError::UnknownObject(self.id))?;
        let previous = std::mem::replace(&mut object.appearance, self.appearance);
        Ok(Box::new(SetAppearanceCommand {
            id: self.id,
            appearance: previous,
        }))
    }

    fn label(&self) -> &'static str {
        "recolor object"
    }
}

/// Moves, rotates, scales or mirrors an object.
#[derive(Debug, Clone, PartialEq)]
pub struct TransformObjectCommand {
    /// The object to change.
    pub id: ObjectId,
    /// Its new transform.
    pub transform: Transform,
}

impl Command for TransformObjectCommand {
    fn apply(&self, scene: &mut Scene) -> Result<Box<dyn Command>, CommandError> {
        let object = scene
            .objects
            .iter_mut()
            .find(|o| o.id == self.id)
            .ok_or(CommandError::UnknownObject(self.id))?;
        let previous = std::mem::replace(&mut object.transform, self.transform);
        Ok(Box::new(TransformObjectCommand {
            id: self.id,
            transform: previous,
        }))
    }

    fn label(&self) -> &'static str {
        "transform object"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        color::Color,
        door::DoorState,
        geometry::Point,
        id::SceneId,
        scene::{ContentHash, Grid, GridKind, Layer, LayerKind},
        wall::Blocking,
    };

    const FLOOR: LayerId = LayerId(1);
    const OBJECTS: LayerId = LayerId(2);

    fn scene() -> Scene {
        Scene::new(
            SceneId(1),
            "test",
            Grid::default(),
            Point::new(30.0, 20.0),
            vec![
                Layer::new(FLOOR, "Floor", LayerKind::Raster),
                Layer::new(OBJECTS, "Objects", LayerKind::Objects),
            ],
        )
    }

    fn object(id: u128) -> PlacedObject {
        PlacedObject {
            id: ObjectId(id),
            layer: OBJECTS,
            asset: ContentHash::parse(&format!("sha256-{}", "a".repeat(64))).unwrap(),
            transform: Transform::at(Point::new(id as f64, 1.0)),
            appearance: Default::default(),
            clip: None,
            opaque: Default::default(),
        }
    }

    fn floor_fill(id: u128, layer: LayerId) -> Fill {
        Fill {
            id: FillId(id),
            layer,
            polygon: vec![
                Point::new(0.0, 0.0),
                Point::new(4.0, 0.0),
                Point::new(4.0, 4.0),
            ],
            texture: ContentHash::parse(&format!("sha256-{}", "b".repeat(64))).unwrap(),
            scale: 1.0,
            tint: None,
            opaque: Default::default(),
        }
    }

    fn wall(id: u128) -> Wall {
        Wall {
            id: WallId(id),
            points: vec![Point::new(0.0, 0.0), Point::new(3.0, 0.0)],
            blocks: Blocking::WALL,
            levels: Vec::new(),
            style: None,
            thickness: None,
            opaque: Default::default(),
        }
    }

    fn door(id: u128, wall: u128) -> Door {
        Door {
            id: DoorId(id),
            wall: WallId(wall),
            segment: 0,
            span: (0.25, 0.75),
            kind: Default::default(),
            state: Default::default(),
            opaque: Default::default(),
        }
    }

    #[test]
    fn door_commands_check_the_wall_and_invert() {
        let mut s = scene();
        assert_eq!(
            AddDoorCommand {
                door: door(1, 1),
                at: None
            }
            .apply(&mut s)
            .unwrap_err(),
            CommandError::UnknownWall(WallId(1))
        );
        AddWallCommand {
            wall: wall(1),
            at: None,
        }
        .apply(&mut s)
        .unwrap();
        let before = s.clone();
        let undo_add = AddDoorCommand {
            door: door(1, 1),
            at: None,
        }
        .apply(&mut s)
        .unwrap();
        let mut open = door(1, 1);
        open.state = DoorState::Open;
        let undo_set = SetDoorCommand { door: open }.apply(&mut s).unwrap();
        undo_set.apply(&mut s).unwrap();
        assert_eq!(s.doors, [door(1, 1)]);
        let mut off = door(1, 1);
        off.segment = 1;
        assert_eq!(
            SetDoorCommand { door: off }.apply(&mut s).unwrap_err(),
            CommandError::DoorOffWall(DoorId(1)),
            "the wall has one segment"
        );
        let undo_remove = RemoveDoorCommand { id: DoorId(1) }.apply(&mut s).unwrap();
        undo_remove.apply(&mut s).unwrap();
        undo_add.apply(&mut s).unwrap();
        assert_eq!(s, before);
    }

    #[test]
    fn path_commands_check_and_invert() {
        let mut s = scene();
        let before = s.clone();
        let road = Path {
            id: PathId(1),
            points: vec![Point::new(0.0, 0.0), Point::new(5.0, 0.0)],
            width: 1.5,
            texture: ContentHash::parse(&format!("sha256-{}", "9".repeat(64))).unwrap(),
            closed: false,
            smooth: true,
            fade: 0.3,
            opaque: Default::default(),
        };
        let undo_add = AddPathCommand {
            path: road.clone(),
            at: None,
        }
        .apply(&mut s)
        .unwrap();
        let mut wider = road.clone();
        wider.width = 3.0;
        let undo_set = SetPathCommand { path: wider }.apply(&mut s).unwrap();
        undo_set.apply(&mut s).unwrap();
        assert_eq!(s.paths[0], road);
        let mut dot = road.clone();
        dot.points.pop();
        assert_eq!(
            SetPathCommand { path: dot }.apply(&mut s).unwrap_err(),
            CommandError::DegeneratePath(PathId(1))
        );
        let undo_remove = RemovePathCommand { id: PathId(1) }.apply(&mut s).unwrap();
        undo_remove.apply(&mut s).unwrap();
        undo_add.apply(&mut s).unwrap();
        assert_eq!(s, before);
    }

    #[test]
    fn resizing_crops_and_extends_terrain_and_undo_restores_it() {
        let mut s = scene();
        s.size = Point::new(4.0, 4.0);
        let mut terrain = Terrain::with_slots(s.size, 4);
        let corner = terrain.index(terrain.width - 1, terrain.height - 1);
        terrain.sample_mut(corner).copy_from_slice(&[0, 0, 0, 255]);
        let first = terrain.index(1, 1);
        terrain.sample_mut(first).copy_from_slice(&[0, 255, 0, 0]);
        s.terrain = Some(terrain);
        let before = s.clone();

        let undo = ResizeMapCommand::to(Point::new(2.0, 6.0))
            .apply(&mut s)
            .unwrap();
        assert_eq!(s.size, Point::new(2.0, 6.0));
        let t = s.terrain.as_ref().unwrap();
        assert_eq!(
            (t.width, t.height),
            (2 * t.samples_per_cell + 1, 6 * t.samples_per_cell + 1)
        );
        assert_eq!(
            t.sample(t.index(1, 1)),
            [0, 255, 0, 0],
            "kept at the top left"
        );
        assert_eq!(
            t.sample(t.index(0, t.height - 1)),
            [255, 0, 0, 0],
            "new rows: slot 1"
        );
        undo.apply(&mut s).unwrap();
        assert_eq!(s, before, "the cropped corner is back");

        for bad in [Point::new(0.0, 5.0), Point::new(5.0, MAX_MAP_CELLS + 1.0)] {
            assert_eq!(
                ResizeMapCommand::to(bad).apply(&mut s).unwrap_err(),
                CommandError::InvalidMapSize
            );
        }
    }

    #[test]
    fn grid_changes_are_inverse() {
        let mut s = scene();
        let before = s.clone();
        let hex = Grid {
            kind: GridKind::HexRow,
            ..Grid::default()
        };
        let undo = SetGridCommand { grid: hex }.apply(&mut s).unwrap();
        assert_eq!(s.grid.kind, GridKind::HexRow);
        undo.apply(&mut s).unwrap();
        assert_eq!(s, before);
    }

    #[test]
    fn layer_changes_are_inverse() {
        let mut s = scene();
        let before = s.clone();
        let mut hidden = s.layers[1].clone();
        hidden.visible = false;
        let undo = SetLayerCommand { layer: hidden }.apply(&mut s).unwrap();
        assert!(!s.layers[1].visible);
        undo.apply(&mut s).unwrap();
        assert_eq!(s, before);
    }

    #[test]
    fn terrain_commands_are_inverse() {
        let mut s = scene();
        let undo_create = SetTerrainCommand {
            terrain: Some(Terrain::with_slots(s.size, 4)),
        }
        .apply(&mut s)
        .unwrap();
        let created = s.clone();
        let texture = ContentHash::parse(&format!("sha256-{}", "c".repeat(64))).unwrap();
        let undo_slot = SetTerrainSlotCommand {
            slot: 1,
            texture: Some(texture),
            scale: 2.0,
            color: None,
        }
        .apply(&mut s)
        .unwrap();
        let patch = WeightPatch {
            x: 0,
            y: 0,
            width: 1,
            height: 1,
            slots: 4,
            weights: vec![0, 255, 0, 0],
        };
        let undo_paint = PaintTerrainCommand { patch }.apply(&mut s).unwrap();
        assert_eq!(s.terrain.as_ref().unwrap().sample(0), [0, 255, 0, 0]);
        undo_paint.apply(&mut s).unwrap();
        undo_slot.apply(&mut s).unwrap();
        assert_eq!(s, created);
        undo_create.apply(&mut s).unwrap();
        assert!(s.terrain.is_none());
        let outside = WeightPatch {
            x: 0,
            y: 0,
            width: 1,
            height: 1,
            slots: 4,
            weights: vec![0; 4],
        };
        assert_eq!(
            PaintTerrainCommand { patch: outside }
                .apply(&mut s)
                .unwrap_err(),
            CommandError::TerrainMismatch
        );
    }

    #[test]
    fn note_commands_are_inverse() {
        let mut s = scene();
        let before = s.clone();
        let note = Note {
            id: NoteId(1),
            key: "1".into(),
            position: Point::new(3.0, 3.0),
            title: "Shrine".into(),
            read_aloud: String::new(),
            gm_notes: String::new(),
            levels: Vec::new(),
            opaque: Default::default(),
        };
        let undo_add = AddNoteCommand {
            note: note.clone(),
            at: None,
        }
        .apply(&mut s)
        .unwrap();
        let mut renamed = note.clone();
        renamed.title = "Flooded Shrine".into();
        let undo_set = SetNoteCommand { note: renamed }.apply(&mut s).unwrap();
        assert_eq!(s.notes[0].title, "Flooded Shrine");
        undo_set.apply(&mut s).unwrap();
        let undo_remove = RemoveNoteCommand { id: NoteId(1) }.apply(&mut s).unwrap();
        undo_remove.apply(&mut s).unwrap();
        assert_eq!(s.notes, [note]);
        undo_add.apply(&mut s).unwrap();
        assert_eq!(s, before);
    }

    #[test]
    fn light_commands_are_inverse() {
        let mut s = scene();
        let before = s.clone();
        let torch = Light::torch(LightId(1), Point::new(2.0, 2.0));
        let undo_add = AddLightCommand {
            light: torch.clone(),
            at: None,
        }
        .apply(&mut s)
        .unwrap();
        assert_eq!(
            AddLightCommand {
                light: torch.clone(),
                at: None
            }
            .apply(&mut s)
            .unwrap_err(),
            CommandError::DuplicateLight(LightId(1))
        );
        let mut off = torch.clone();
        off.on = false;
        let undo_set = SetLightCommand { light: off }.apply(&mut s).unwrap();
        assert!(!s.lights[0].on);
        undo_set.apply(&mut s).unwrap();
        let undo_remove = RemoveLightCommand { id: LightId(1) }.apply(&mut s).unwrap();
        undo_remove.apply(&mut s).unwrap();
        assert_eq!(s.lights, [torch]);
        undo_add.apply(&mut s).unwrap();
        assert_eq!(s, before);
    }

    #[test]
    fn wall_commands_are_inverse() {
        let mut s = scene();
        let before = s.clone();
        let undo_add = AddWallCommand {
            wall: wall(1),
            at: None,
        }
        .apply(&mut s)
        .unwrap();
        let added = s.clone();
        let mut moved = wall(1);
        moved.points.push(Point::new(3.0, 3.0));
        let undo_set = SetWallCommand { wall: moved }.apply(&mut s).unwrap();
        assert_eq!(s.walls[0].points.len(), 3);
        undo_set.apply(&mut s).unwrap();
        assert_eq!(s, added);
        let undo_remove = RemoveWallCommand { id: WallId(1) }.apply(&mut s).unwrap();
        undo_remove.apply(&mut s).unwrap();
        assert_eq!(s, added);
        undo_add.apply(&mut s).unwrap();
        assert_eq!(s, before);
    }

    #[test]
    fn walls_need_two_points_and_a_new_id() {
        let mut s = scene();
        AddWallCommand {
            wall: wall(1),
            at: None,
        }
        .apply(&mut s)
        .unwrap();
        let again = AddWallCommand {
            wall: wall(1),
            at: None,
        };
        assert_eq!(
            again.apply(&mut s).unwrap_err(),
            CommandError::DuplicateWall(WallId(1))
        );
        let mut dot = wall(2);
        dot.points.pop();
        let degenerate = AddWallCommand {
            wall: dot,
            at: None,
        };
        assert_eq!(
            degenerate.apply(&mut s).unwrap_err(),
            CommandError::DegenerateWall(WallId(2))
        );
    }

    #[test]
    fn add_and_remove_fill_are_inverse() {
        let mut s = scene();
        AddFillCommand {
            fill: floor_fill(1, FLOOR),
            at: None,
        }
        .apply(&mut s)
        .unwrap();
        let before = s.clone();
        let inverse = AddFillCommand {
            fill: floor_fill(2, FLOOR),
            at: Some(0),
        }
        .apply(&mut s)
        .unwrap();
        assert_eq!(s.fills[0].id, FillId(2), "inserted at the bottom");
        inverse.apply(&mut s).unwrap();
        assert_eq!(s, before);
        let undo = RemoveFillCommand { id: FillId(1) }.apply(&mut s).unwrap();
        assert!(s.fills.is_empty());
        undo.apply(&mut s).unwrap();
        assert_eq!(s, before);
    }

    #[test]
    fn fills_need_three_points_and_go_on_any_layer() {
        let mut s = scene();
        let on_objects = AddFillCommand {
            fill: floor_fill(1, OBJECTS),
            at: None,
        };
        on_objects.apply(&mut s).unwrap();
        s.fills.clear();
        let mut line = floor_fill(2, FLOOR);
        line.polygon.pop();
        let degenerate = AddFillCommand {
            fill: line,
            at: None,
        };
        assert_eq!(
            degenerate.apply(&mut s).unwrap_err(),
            CommandError::DegenerateFill(FillId(2))
        );
        assert!(s.fills.is_empty());
    }

    #[test]
    fn set_fill_replaces_and_restores() {
        let mut s = scene();
        AddFillCommand {
            fill: floor_fill(1, FLOOR),
            at: None,
        }
        .apply(&mut s)
        .unwrap();
        let before = s.clone();
        let mut changed = floor_fill(1, FLOOR);
        changed.scale = 2.0;
        let undo = SetFillCommand { fill: changed }.apply(&mut s).unwrap();
        assert_eq!(s.fills[0].scale, 2.0);
        undo.apply(&mut s).unwrap();
        assert_eq!(s, before);
        let moved = SetFillCommand {
            fill: floor_fill(1, OBJECTS),
        };
        moved.apply(&mut s).unwrap();
        assert_eq!(s.fills[0].layer, OBJECTS, "to another layer");
    }

    #[test]
    fn layers_are_added_moved_and_removed_when_empty() {
        let mut s = scene();
        let before = s.clone();
        let roofs = Layer::new(LayerId(7), "Roofs", LayerKind::Overhead);
        let undo_add = AddLayerCommand {
            layer: roofs,
            at: 99,
        }
        .apply(&mut s)
        .unwrap();
        assert_eq!(s.layers.last().unwrap().id, LayerId(7), "on top");
        let undo_move = MoveLayerCommand {
            id: LayerId(7),
            to: 0,
        }
        .apply(&mut s)
        .unwrap();
        assert_eq!(s.layers[0].id, LayerId(7));
        undo_move.apply(&mut s).unwrap();
        assert_eq!(s.layers.last().unwrap().id, LayerId(7));
        PlaceObjectCommand::on_top(PlacedObject {
            layer: LayerId(7),
            ..object(1)
        })
        .apply(&mut s)
        .unwrap();
        assert_eq!(
            RemoveLayerCommand { id: LayerId(7) }
                .apply(&mut s)
                .unwrap_err(),
            CommandError::LayerInUse(LayerId(7))
        );
        s.objects.clear();
        undo_add.apply(&mut s).unwrap();
        assert_eq!(s, before);
    }

    #[test]
    fn place_then_inverse_restores_scene() {
        let mut s = scene();
        let before = s.clone();
        let inverse = PlaceObjectCommand::on_top(object(7)).apply(&mut s).unwrap();
        assert_eq!(s.objects, [object(7)]);
        inverse.apply(&mut s).unwrap();
        assert_eq!(s, before);
    }

    #[test]
    fn remove_and_undo_keeps_draw_order() {
        let mut s = scene();
        for id in 1..=3 {
            PlaceObjectCommand::on_top(object(id))
                .apply(&mut s)
                .unwrap();
        }
        let before = s.clone();
        let inverse = RemoveObjectCommand { id: ObjectId(2) }
            .apply(&mut s)
            .unwrap();
        assert_eq!(s.objects.iter().map(|o| o.id.0).collect::<Vec<_>>(), [1, 3]);
        inverse.apply(&mut s).unwrap();
        assert_eq!(s, before);
    }

    #[test]
    fn transform_inverse_restores_previous_transform() {
        let mut s = scene();
        PlaceObjectCommand::on_top(object(1)).apply(&mut s).unwrap();
        let before = s.clone();
        let mut moved = Transform::at(Point::new(9.5, 4.0));
        moved.rotation = 90.0;
        let inverse = TransformObjectCommand {
            id: ObjectId(1),
            transform: moved,
        }
        .apply(&mut s)
        .unwrap();
        assert_eq!(s.objects[0].transform, moved);
        inverse.apply(&mut s).unwrap();
        assert_eq!(s, before);
    }

    #[test]
    fn invalid_commands_leave_the_scene_unchanged() {
        let mut s = scene();
        PlaceObjectCommand::on_top(object(1)).apply(&mut s).unwrap();
        let before = s.clone();
        let unknown_layer = PlacedObject {
            layer: LayerId(99),
            ..object(3)
        };
        let cases: Vec<(Box<dyn Command>, CommandError)> = vec![
            (
                Box::new(PlaceObjectCommand::on_top(object(1))),
                CommandError::DuplicateObject(ObjectId(1)),
            ),
            (
                Box::new(PlaceObjectCommand::on_top(unknown_layer)),
                CommandError::UnknownLayer(LayerId(99)),
            ),
            (
                Box::new(RemoveObjectCommand { id: ObjectId(42) }),
                CommandError::UnknownObject(ObjectId(42)),
            ),
        ];
        for (command, expected) in cases {
            assert_eq!(command.apply(&mut s).unwrap_err(), expected, "{command:?}");
            assert_eq!(s, before);
        }
    }

    #[test]
    fn composite_is_one_step_and_all_or_nothing() {
        let mut s = scene();
        PlaceObjectCommand::on_top(object(1)).apply(&mut s).unwrap();
        PlaceObjectCommand::on_top(object(2)).apply(&mut s).unwrap();
        let before = s.clone();

        let both = CompositeCommand {
            label: "remove objects",
            commands: vec![
                Box::new(RemoveObjectCommand { id: ObjectId(2) }),
                Box::new(RemoveObjectCommand { id: ObjectId(1) }),
            ],
        };
        let inverse = both.apply(&mut s).unwrap();
        assert!(s.objects.is_empty());
        assert_eq!(inverse.label(), "remove objects");
        inverse.apply(&mut s).unwrap();
        assert_eq!(
            s, before,
            "undo restores both, in their original draw order"
        );

        let failing = CompositeCommand {
            label: "x",
            commands: vec![
                Box::new(RemoveObjectCommand { id: ObjectId(1) }),
                Box::new(RemoveObjectCommand { id: ObjectId(9) }),
            ],
        };
        assert_eq!(
            failing.apply(&mut s).unwrap_err(),
            CommandError::UnknownObject(ObjectId(9))
        );
        assert_eq!(
            s, before,
            "a failing part reverts the parts already applied"
        );
    }

    #[test]
    fn appearance_change_is_undoable() {
        let mut s = scene();
        PlaceObjectCommand::on_top(object(1)).apply(&mut s).unwrap();
        let before = s.clone();
        let green = Appearance {
            tint: None,
            mask_color: Some(Color::rgb(0x3a, 0x5f, 0x2b)),
        };
        let inverse = SetAppearanceCommand {
            id: ObjectId(1),
            appearance: green,
        }
        .apply(&mut s)
        .unwrap();
        assert_eq!(s.objects[0].appearance, green);
        inverse.apply(&mut s).unwrap();
        assert_eq!(s, before);
    }

    #[test]
    fn content_hash_validation() {
        assert!(ContentHash::parse(&format!("sha256-{}", "0f".repeat(32))).is_some());
        assert!(ContentHash::parse("sha256-xyz").is_none());
        assert!(ContentHash::parse(&format!("md5-{}", "0".repeat(64))).is_none());
        assert!(ContentHash::parse(&format!("sha256-{}", "A".repeat(64))).is_none());
    }
}
