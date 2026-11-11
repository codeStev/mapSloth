//! Background plugins (ADR-0038): started with the app, e.g. a server. They
//! reach the open map from any thread through [`Host`], which runs their
//! work on the app's main thread between frames.

use std::sync::{Arc, mpsc};

use mapsloth_application::{
    editor::SceneEditor,
    ports::{AssetImages, AssetLibrary, AssetLookup, IdGenerator},
    selection::Selection,
};
use mapsloth_domain::{color::Color, id::LayerId};

use crate::ToolSettings;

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

/// Work for the main thread.
pub type HostJob = Box<dyn FnOnce(&mut HostContext) + Send>;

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
        let (tx, rx) = mpsc::sync_channel(1);
        let job: HostJob = Box::new(move |cx| {
            let _ = tx.send(f(cx));
        });
        if !(self.send)(job) {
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
    fn start(&mut self, host: Host) -> Result<String, String>;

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
