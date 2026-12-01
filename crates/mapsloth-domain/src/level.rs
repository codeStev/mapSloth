//! Levels (floors) of a map (ADR-0032). Each level owns its art: layers,
//! objects, fills, terrain, liquids and paths. Walls, lights, notes and
//! portals belong to the whole map and name the levels they apply to.
//!
//! The scene holds the current level's art in its own fields, so tools,
//! renderer and bake work on it unchanged; the other levels wait in
//! [`crate::scene::Scene::other_levels`] and are swapped in by switching.

use crate::{
    fill::Fill,
    fluid::Fluid,
    id::LevelId,
    opaque::Opaque,
    path::Path,
    scene::{Layer, PlacedObject},
    terrain::{Paint, Terrain},
};

/// Name and height of a level.
#[derive(Debug, Clone, PartialEq)]
pub struct LevelInfo {
    /// Stable id; walls, lights and portals refer to it.
    pub id: LevelId,
    /// Display name, e.g. "Ground floor".
    pub name: String,
    /// Elevation of its floor, in the grid's unit.
    pub elevation: f64,
    /// Height up to the next floor, in the grid's unit.
    pub height: f64,
}

impl LevelInfo {
    /// The level of a map that has only one: id 0, "Ground floor".
    pub fn ground() -> Self {
        Self {
            id: LevelId(0),
            name: "Ground floor".into(),
            elevation: 0.0,
            height: 10.0,
        }
    }
}

/// A level that isn't the current one, with its art.
#[derive(Debug, Clone, PartialEq)]
pub struct Level {
    /// Name and height.
    pub info: LevelInfo,
    /// Layers in draw order.
    pub layers: Vec<Layer>,
    /// Objects in draw order.
    pub objects: Vec<PlacedObject>,
    /// Floor fills.
    pub fills: Vec<Fill>,
    /// Painted terrain.
    pub terrain: Option<Terrain>,
    /// Paint on its layers.
    pub paints: Vec<Paint>,
    /// Liquids.
    pub fluids: Vec<Fluid>,
    /// Paths.
    pub paths: Vec<Path>,
    /// File content of the level not modeled by the domain.
    pub opaque: Opaque,
}

/// Whether an element with level set `levels` is on `level` (an empty
/// set means every level).
pub fn on_level(levels: &[LevelId], level: LevelId) -> bool {
    levels.is_empty() || levels.contains(&level)
}
