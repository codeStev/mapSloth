//! Mods (ADR-0134): what a runtime for mods offers the app. Mods
//! themselves don't use this crate; they are written against the WIT
//! interface `mapsloth:mods`.

use std::{fmt, path::Path, sync::Arc};

use crate::{Exporter, Importer, Tool, ToolContext};

/// What a mod may do, beyond showing its own tools and menu entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Capability {
    /// Read the open map.
    ReadMap,
    /// Change the open map.
    EditMap,
    /// Search the asset library.
    ReadAssets,
}

impl Capability {
    /// Every capability.
    pub const ALL: [Self; 3] = [Self::ReadMap, Self::EditMap, Self::ReadAssets];

    /// Its name in a mod's manifest and in the settings.
    pub fn key(self) -> &'static str {
        match self {
            Self::ReadMap => "read-map",
            Self::EditMap => "edit-map",
            Self::ReadAssets => "read-assets",
        }
    }

    /// The capability named `key`.
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.key() == key)
    }

    /// What it allows, for the user.
    pub fn says(self) -> &'static str {
        match self {
            Self::ReadMap => "Read the open map",
            Self::EditMap => "Change the open map (you can undo it)",
            Self::ReadAssets => "Search your asset library",
        }
    }
}

/// What a mod says about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModInfo {
    /// Its id, e.g. `example.cave-maker`: letters, digits, `.`, `-`, `_`.
    pub id: String,
    /// Its name.
    pub name: String,
    /// Its version.
    pub version: String,
    /// Who made it.
    pub author: String,
    /// What it does, in a sentence or two.
    pub description: String,
    /// What it wants to do, in [`Capability::ALL`]'s order.
    pub capabilities: Vec<Capability>,
}

/// Why something with a mod went wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModError {
    /// Reading or writing its file failed.
    Io(String),
    /// The file isn't a mod this version can run.
    Invalid(String),
    /// The mod failed while it ran, or took too long.
    Failed(String),
}

impl fmt::Display for ModError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "could not read or write the mod: {e}"),
            Self::Invalid(e) => write!(f, "not a mod this version can run: {e}"),
            Self::Failed(e) => write!(f, "the mod failed: {e}"),
        }
    }
}

impl std::error::Error for ModError {}

/// Something a mod does with the map at the press of a menu entry.
/// Named `*MapCommand`.
pub trait MapCommand: Send {
    /// Stable id, e.g. `mod:example.cave-maker:make-cave`.
    fn id(&self) -> &str;

    /// What the menu shows.
    fn title(&self) -> &str;

    /// Does it, as one step to undo; returns a line for the status bar.
    /// If it fails, the map is as before.
    fn run(&mut self, cx: &mut ToolContext) -> Result<String, ModError>;
}

/// What a running mod adds to the app.
#[derive(Default)]
pub struct ModParts {
    /// Tools beside the built-in ones.
    pub tools: Vec<Box<dyn Tool>>,
    /// Entries of the Mods menu.
    pub commands: Vec<Box<dyn MapCommand>>,
    /// Export formats.
    pub exporters: Vec<Arc<dyn Exporter>>,
    /// Map formats that open.
    pub importers: Vec<Arc<dyn Importer>>,
}

/// Keeps the installed mods and runs them. Named `*ModRuntime`.
pub trait ModRuntime: Send + Sync {
    /// The folder the installed mods are kept in.
    fn folder(&self) -> &Path;

    /// The installed mods, by name; files that can't be read are left out.
    fn installed(&self) -> Vec<ModInfo>;

    /// Reads the mod file at `path` without installing or running it.
    fn inspect(&self, path: &Path) -> Result<ModInfo, ModError>;

    /// Copies the mod file at `path` to the installed ones, over an older
    /// version of the same mod. It doesn't run yet.
    fn install(&self, path: &Path) -> Result<ModInfo, ModError>;

    /// Deletes the installed mod `id`.
    fn remove(&self, id: &str) -> Result<(), ModError>;

    /// Starts the installed mod `id`; it may do what `granted` allows. It
    /// is refused if it wants more.
    fn start(&self, id: &str, granted: &[Capability]) -> Result<ModParts, ModError>;

    /// The last lines mod `id` logged, and how it failed, oldest first.
    fn log(&self, id: &str) -> Vec<String>;
}
