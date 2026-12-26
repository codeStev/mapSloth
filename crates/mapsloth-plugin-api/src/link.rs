//! Sending a map straight into a running VTT (ADR-0073).

use std::{fmt, sync::Arc};

use mapsloth_application::{
    bake::{LevelBake, SeparateArt},
    progress::{Cancelled, Steps},
};
use mapsloth_domain::{door::DoorSound, geometry::Point, scene::Scene};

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

/// A folder for scenes in a world (folders may be nested).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct VttFolder {
    /// Its names from the top level down, e.g. `["Campaign", "Act 1"]`.
    pub path: Vec<String>,
    /// The VTT's id for it.
    pub id: String,
}

impl VttFolder {
    /// The path as shown, e.g. `Campaign / Act 1`.
    pub fn label(&self) -> String {
        self.path.join(" / ")
    }
}

/// A scene in a world.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VttScene {
    /// The VTT's id for it.
    pub id: String,
    /// Its name.
    pub name: String,
    /// The folder (id) it is in; `None`: the top level.
    pub folder: Option<String>,
}

/// A world's scene folders and scenes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VttStructure {
    /// The folders, sorted by path.
    pub folders: Vec<VttFolder>,
    /// The scenes, sorted by name.
    pub scenes: Vec<VttScene>,
}

/// What a world holds under a scene id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneState {
    /// No scene.
    Missing,
    /// A scene MapSloth sent: an update keeps what was added in the VTT.
    Sent,
    /// A scene MapSloth didn't send (e.g. imported by hand): an update
    /// replaces all its walls, lights, regions and levels.
    Other,
}

/// How the VTT shows a sent scene (ADR-0080).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SceneOptions {
    /// Listed in the VTT's scene navigation.
    pub navigation: bool,
    /// Made the scene the players see.
    pub activate: bool,
    /// Where the scene opens: the view's center (grid units) and zoom
    /// (logical pixels per cell); `None` keeps the scene's own.
    pub start_view: Option<(Point, f64)>,
}

impl Default for SceneOptions {
    fn default() -> Self {
        Self {
            navigation: true,
            activate: false,
            start_view: None,
        }
    }
}

/// Where a send goes.
#[derive(Debug, Clone, Copy)]
pub struct Destination<'a> {
    /// The world.
    pub world: &'a World,
    /// The scene (id) created or updated, e.g. [`VttLink::scene_id`].
    pub scene: &'a str,
    /// The folder (id) the scene goes into; `None`: a new scene at the top
    /// level, an existing one stays where it is.
    pub folder: Option<&'a str>,
    /// The map's file name: names the images' folder if the scene has no
    /// name (ADR-0079: `worlds/<world>/scenes/<scene>/`).
    pub files: &'a str,
    /// Opaque images in a smaller, lossy format (ADR-0079); else lossless.
    pub smaller_images: bool,
    /// How the VTT shows the scene.
    pub options: SceneOptions,
}

/// A door sound's audio as the VTT plays it (ADR-0085): opening and
/// closing, as encoded files (Ogg Vorbis for Foundry).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoorSoundFiles {
    /// Played when the door opens.
    pub open: Vec<u8>,
    /// Played when it closes.
    pub close: Vec<u8>,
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
    /// The scene the open map was last sent to there (`None`: its own).
    pub scene: Option<String>,
    /// The connection sends opaque images smaller (ADR-0079).
    pub smaller_images: bool,
    /// How the scene is shown (the connection's navigation; services
    /// never activate it or set its start view by themselves).
    pub options: SceneOptions,
}

// The key never shows in debug output (the connection hides it).
impl fmt::Debug for VttTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VttTarget")
            .field("link", &self.link.id())
            .field("connection", &self.connection)
            .field("world", &self.world)
            .field("scene", &self.scene)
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
    /// Images not uploaded because the VTT has them already (unchanged).
    pub unchanged: usize,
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
    /// The user stopped it.
    Cancelled,
}

impl From<Cancelled> for LinkError {
    fn from(_: Cancelled) -> Self {
        Self::Cancelled
    }
}

impl fmt::Display for LinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Connect(e) => write!(f, "could not reach the relay: {e}"),
            Self::Refused(e) => write!(f, "the relay refused the API key: {e}"),
            Self::Remote(e) => write!(f, "the VTT answered with an error: {e}"),
            Self::Encode(e) => write!(f, "could not encode the map: {e}"),
            Self::Cancelled => Cancelled.fmt(f),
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

    /// The id `scene` gets in the VTT when it is sent as a new scene.
    fn scene_id(&self, scene: &Scene) -> String;

    /// What `world` holds under scene id `id`.
    fn scene_state(
        &self,
        connection: &Connection,
        world: &World,
        id: &str,
    ) -> Result<SceneState, LinkError>;

    /// The scene folders and scenes of `world`.
    fn structure(&self, connection: &Connection, world: &World) -> Result<VttStructure, LinkError>;

    /// Creates a folder for scenes named `name` in `world`, inside
    /// `parent` (`None`: at the top level).
    fn create_folder(
        &self,
        connection: &Connection,
        world: &World,
        name: &str,
        parent: Option<&VttFolder>,
    ) -> Result<VttFolder, LinkError>;

    /// The audio of door sound `sound` as the VTT plays it, fetched from
    /// world `world` (its id, [`World::id`]) for a preview (ADR-0086).
    /// Links that can't fetch it return an error.
    fn door_sound(
        &self,
        connection: &Connection,
        world: &str,
        sound: DoorSound,
    ) -> Result<DoorSoundFiles, LinkError> {
        let _ = (connection, world, sound);
        Err(LinkError::Remote(format!(
            "{} plays no door sounds",
            self.name()
        )))
    }

    /// Sends `scene` with its baked levels (bottom first) and what the VTT
    /// draws itself (door images, tiles) `to` a world: creates the scene or
    /// updates it (see [`SceneState`]); `progress` hears each step
    /// and may stop it as long as the scene in the VTT is as it was; once
    /// it is being changed, the send goes on to its end.
    fn send(
        &self,
        connection: &Connection,
        to: &Destination<'_>,
        scene: &Scene,
        levels: &[LevelBake],
        art: &SeparateArt,
        progress: &mut Steps<'_>,
    ) -> Result<Sent, LinkError>;
}
