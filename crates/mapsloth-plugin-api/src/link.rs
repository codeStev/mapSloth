//! Sending a map straight into a running VTT (ADR-0073).

use std::{fmt, sync::Arc};

use mapsloth_application::bake::{DoorImage, LevelBake};
use mapsloth_domain::scene::Scene;

use crate::Exporter;

/// Where a [`VttLink`] connects: a relay's address and its API key.
#[derive(Clone, PartialEq, Eq)]
pub struct Connection {
    /// The relay's base URL, e.g. `http://host:3010`.
    pub url: String,
    /// The API key (a secret: never shown or logged).
    pub key: String,
}

// The key never shows in debug output.
impl fmt::Debug for Connection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Connection")
            .field("url", &self.url)
            .field("key", &"…")
            .finish()
    }
}

/// A world (game) a link reaches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct World {
    /// The link's id for it (every request names it).
    pub id: String,
    /// The world's own id, e.g. `my-campaign`.
    pub world: String,
    /// Its title.
    pub title: String,
    /// The VTT's version, e.g. `14.367`.
    pub version: String,
    /// The game system, e.g. `Dungeons & Dragons Fifth Edition`.
    pub system: String,
    /// Whether it can be reached now (a GM has it open).
    pub online: bool,
}

/// Where the user sends maps: the link, its connection and the world
/// last picked in the export dialog (ADR-0074). Services send only there.
#[derive(Clone)]
pub struct VttTarget {
    /// The VTT.
    pub link: Arc<dyn VttLink>,
    /// Its relay and key.
    pub connection: Connection,
    /// The picked world's id (the link's, [`World::id`]).
    pub world: String,
}

// The key never shows in debug output (the connection hides it).
impl fmt::Debug for VttTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VttTarget")
            .field("link", &self.link.id())
            .field("connection", &self.connection)
            .field("world", &self.world)
            .finish()
    }
}

/// What a send did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sent {
    /// The scene was new (else it was updated).
    pub created: bool,
    /// Images uploaded.
    pub images: usize,
    /// Documents of an earlier send removed (gone or changed).
    pub removed: usize,
}

/// Why talking to a VTT failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkError {
    /// The relay couldn't be reached.
    Connect(String),
    /// The relay refused the key.
    Refused(String),
    /// The relay or the VTT answered with an error.
    Remote(String),
    /// Encoding the map failed.
    Encode(String),
}

impl fmt::Display for LinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Connect(e) => write!(f, "could not reach the relay: {e}"),
            Self::Refused(e) => write!(f, "the relay refused the API key: {e}"),
            Self::Remote(e) => write!(f, "the VTT answered with an error: {e}"),
            Self::Encode(e) => write!(f, "could not encode the map: {e}"),
        }
    }
}

impl std::error::Error for LinkError {}

/// A running VTT a map is sent to directly, through a relay (ADR-0073).
/// Named `*VttLink`.
pub trait VttLink: Send + Sync {
    /// Stable id, e.g. `foundry`: names its settings and its key file.
    fn id(&self) -> &str;

    /// Display name, e.g. `Foundry VTT`.
    fn name(&self) -> &str;

    /// The format sent: its bake options and what it takes along.
    fn exporter(&self) -> &dyn Exporter;

    /// The worlds `connection` reaches, online or not.
    fn worlds(&self, connection: &Connection) -> Result<Vec<World>, LinkError>;

    /// Whether `world` already has `scene` from an earlier send.
    fn has_scene(
        &self,
        connection: &Connection,
        world: &World,
        scene: &Scene,
    ) -> Result<bool, LinkError>;

    /// Sends `scene` with its baked levels (bottom first) and the door
    /// images the VTT draws itself into `world`: creates the scene or
    /// updates the one sent before, keeping what was added in the VTT.
    /// `folder` names where its images go; `progress` hears each step.
    #[allow(clippy::too_many_arguments)]
    fn send(
        &self,
        connection: &Connection,
        world: &World,
        scene: &Scene,
        levels: &[LevelBake],
        doors: &[DoorImage],
        folder: &str,
        progress: &mut dyn FnMut(&str),
    ) -> Result<Sent, LinkError>;
}
