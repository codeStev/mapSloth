//! Background plugins (ADR-0038): started with the app, e.g. a server. They
//! reach the open map from any thread through [`Host`], which runs their
//! work on the app's main thread between frames.

use std::{
    fmt,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
};

use mapsloth_application::{
    editor::SceneEditor,
    ports::{AssetImages, AssetLibrary, AssetLookup, IdGenerator, RepositoryError},
    selection::Selection,
};
use mapsloth_domain::{color::Color, geometry::Point, id::LayerId};

use crate::{ImportError, ToolSettings, VttTarget};

/// What a host call may use: the open map and the app's ports. Every scene
/// change goes through the editor (commands, undoable, ADR-0006).
pub struct HostContext<'a> {
    /// Executes commands on the scene, with undo and transactions.
    pub editor: &'a mut SceneEditor,
    /// Selected objects and element.
    pub selection: &'a mut Selection,
    /// Source of ids for new elements.
    pub ids: &'a mut dyn IdGenerator,
    /// The asset library (search, details).
    pub library: &'a dyn AssetLibrary,
    /// Asset sizes and properties for placing and drawing.
    pub assets: &'a dyn AssetLookup,
    /// Decodes asset images (baking).
    pub images: &'a dyn AssetImages,
    /// The layer new objects go on (`None`: the map has no object layer).
    pub target_layer: Option<LayerId>,
    /// The palette colour; `None` keeps assets' own colours.
    pub color: Option<Color>,
    /// The status bar message.
    pub status: &'a mut String,
}

/// The open map as a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentState {
    /// Where it is saved (`None`: never saved).
    pub path: Option<PathBuf>,
    /// Its name as the title bar shows it.
    pub title: String,
    /// Whether it has unsaved changes.
    pub dirty: bool,
}

/// File-level actions on the open map, done by the host. They never ask
/// the user: callers check [`DocumentState`] first (unsaved changes).
pub trait Documents {
    /// The open map's file state.
    fn state(&self) -> DocumentState;

    /// Saves the map, to `path` if given (then it is saved there from now
    /// on); returns where it was saved.
    fn save(&mut self, path: Option<&Path>) -> Result<PathBuf, DocumentError>;

    /// Opens the map at `path` (also other tools' maps the app imports),
    /// dropping the open one; returns a status line.
    fn open(&mut self, path: &Path) -> Result<String, DocumentError>;

    /// Starts a new, empty map of `size` cells, dropping the open one.
    fn new_map(&mut self, size: Point);

    /// Where the user sends maps (ADR-0074): the VTT world last picked in
    /// the export dialog, with its relay and key; `None` if they never
    /// picked one. Services send nowhere else.
    fn vtt_target(&self) -> Option<VttTarget> {
        None
    }
}

/// Why a file action on the open map failed.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum DocumentError {
    /// The map was never saved and no path was given.
    NoPath,
    /// Reading or writing the map file failed.
    File {
        /// The file.
        path: PathBuf,
        /// What went wrong.
        error: RepositoryError,
    },
    /// Importing another tool's map failed.
    Import {
        /// The file.
        path: PathBuf,
        /// What went wrong.
        error: ImportError,
    },
}

impl fmt::Display for DocumentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoPath => f.write_str("the map has no file yet"),
            Self::File { path, error } => write!(f, "{}: {error}", path.display()),
            Self::Import { path, error } => write!(f, "{}: {error}", path.display()),
        }
    }
}

impl std::error::Error for DocumentError {}

/// Why a service could not start.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ServiceError {
    /// Something it needs is taken, e.g. its network port.
    InUse(String),
    /// Starting failed otherwise.
    Failed(String),
}

impl fmt::Display for ServiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InUse(what) => write!(f, "{what} is in use"),
            Self::Failed(e) => f.write_str(e),
        }
    }
}

impl std::error::Error for ServiceError {}

/// Work on the open map.
pub type MapJob = Box<dyn FnOnce(&mut HostContext) + Send>;

/// Work on the open map's file.
pub type DocumentJob = Box<dyn FnOnce(&mut dyn Documents) + Send>;

/// Work for the main thread: on the open map or on its file.
pub enum HostJob {
    /// Runs with the open map.
    Map(MapJob),
    /// Runs with the map's file actions.
    Document(DocumentJob),
}

/// Why a host call didn't run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostGone;

impl std::fmt::Display for HostGone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MapSloth is closing")
    }
}

impl std::error::Error for HostGone {}

/// A handle to the running app, usable from any thread.
#[derive(Clone)]
pub struct Host {
    send: Arc<dyn Fn(HostJob) -> bool + Send + Sync>,
}

impl Host {
    /// A host that hands jobs to `send` (false: the app is gone).
    pub fn new(send: impl Fn(HostJob) -> bool + Send + Sync + 'static) -> Self {
        Self {
            send: Arc::new(send),
        }
    }

    /// Runs `f` on the main thread with the open map and waits for its
    /// result. Don't call it from the main thread (it would wait forever).
    pub fn call<R: Send + 'static>(
        &self,
        f: impl FnOnce(&mut HostContext) -> R + Send + 'static,
    ) -> Result<R, HostGone> {
        self.run(|tx| HostJob::Map(Box::new(move |cx| drop(tx.send(f(cx))))))
    }

    /// Runs `f` on the main thread with the map's file actions and waits
    /// for its result. Don't call it from the main thread.
    pub fn call_documents<R: Send + 'static>(
        &self,
        f: impl FnOnce(&mut dyn Documents) -> R + Send + 'static,
    ) -> Result<R, HostGone> {
        self.run(|tx| HostJob::Document(Box::new(move |d| drop(tx.send(f(d))))))
    }

    fn run<R: Send + 'static>(
        &self,
        job: impl FnOnce(mpsc::SyncSender<R>) -> HostJob,
    ) -> Result<R, HostGone> {
        let (tx, rx) = mpsc::sync_channel(1);
        if !(self.send)(job(tx)) {
            return Err(HostGone);
        }
        rx.recv().map_err(|_| HostGone)
    }
}

/// A background plugin (e.g. a server). Named `*Service`.
pub trait Service: Send {
    /// Stable id, e.g. `mapsloth.mcp`.
    fn id(&self) -> &str;

    /// Display name, e.g. `MCP server`.
    fn name(&self) -> &str;

    /// Starts the service; it reaches the map through `host`. Returns a
    /// line for the status bar (e.g. where it listens).
    fn start(&mut self, host: Host) -> Result<String, ServiceError>;

    /// Stops the service (it may be started again).
    fn stop(&mut self);

    /// Options to keep for the next session (e.g. a port).
    fn settings(&self) -> ToolSettings {
        ToolSettings::new()
    }

    /// Takes over options kept from an earlier session.
    fn restore(&mut self, _settings: &ToolSettings) {}
}

#[cfg(test)]
mod tests {
    use std::thread;

    use super::*;

    #[test]
    fn a_closed_host_reports_it() {
        let host = Host::new(|_| false);
        assert_eq!(host.call(|_| 1), Err(HostGone));
    }

    #[test]
    fn a_job_dropped_unrun_doesnt_hang() {
        // The app takes the job but closes before running it.
        let host = Host::new(|job| {
            thread::spawn(move || drop(job));
            true
        });
        assert_eq!(host.call(|_| 1), Err(HostGone));
    }
}
