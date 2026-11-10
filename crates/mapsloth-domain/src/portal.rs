//! Portals: areas that move tokens somewhere else, on the same map
//! (stairs, teleporters) or to an anchor in another map (spec `portals`).
//! Links to other maps point at ids, never coordinates.

use crate::{
    geometry::Rect,
    id::{AnchorId, LevelId, PortalId, SceneId},
    opaque::Opaque,
};

/// An area a portal starts or ends at.
#[derive(Debug, Clone, PartialEq)]
pub struct Anchor {
    /// Stable id; other maps link to it.
    pub id: AnchorId,
    /// The area in grid units.
    pub rect: Rect,
    /// Direction a token faces after arriving, in degrees.
    pub facing: f64,
}

/// Where a portal leads.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    /// Not linked yet.
    None,
    /// Another area on this map.
    Here(Anchor),
    /// An anchor in another map.
    Elsewhere {
        /// The other map's scene id.
        scene: SceneId,
        /// The anchor there.
        anchor: AnchorId,
        /// Where to find the map file, relative to this map's file (a hint).
        file: Option<String>,
        /// The target's label, for display.
        label: String,
    },
}

/// What sets a portal off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Trigger {
    /// Entering the area.
    #[default]
    Enter,
    /// Interacting with it.
    Interact,
    /// Only the game master moves tokens.
    Gm,
}

/// A portal.
#[derive(Debug, Clone, PartialEq)]
pub struct Portal {
    /// Stable id.
    pub id: PortalId,
    /// Short name, e.g. "Stairs down".
    pub label: String,
    /// Where it starts.
    pub anchor: Anchor,
    /// Where it leads.
    pub target: Target,
    /// Works both ways.
    pub bidirectional: bool,
    /// What sets it off.
    pub trigger: Trigger,
    /// Change of elevation when passing, in the grid's unit.
    pub elevation_change: f64,
    /// Active (not dormant).
    pub active: bool,
    /// Levels it is on (empty = every level).
    pub levels: Vec<LevelId>,
    /// File content not modeled by the domain (transmits, condition, shape, …).
    pub opaque: Opaque,
}
