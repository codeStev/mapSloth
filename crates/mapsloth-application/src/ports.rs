//! Driven ports: traits the application needs, implemented by adapters.
//! Implementors are named after their port (`docs/architecture/naming.adl`).
//! Methods are designed with the milestones that use them.

use std::{
    ffi::{CStr, c_void},
    fmt,
    path::Path,
};

use mapsloth_domain::{geometry::Point, id::ObjectId, scene::Scene};

use crate::camera::Camera;

/// Loads and saves scenes (implemented by `mapsloth-adapter-file`).
pub trait SceneRepository {
    /// Reads the scene stored at `path`.
    fn load(&self, path: &Path) -> Result<Scene, RepositoryError>;

    /// Stores `scene` at `path`, replacing what's there only once the new
    /// content is complete.
    fn save(&self, scene: &Scene, path: &Path) -> Result<(), RepositoryError>;
}

/// Why a scene could not be loaded or saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepositoryError {
    /// Nothing is stored at the given location.
    NotFound,
    /// Reading or writing failed.
    Io(String),
    /// The stored data is damaged or doesn't match the format.
    Invalid(String),
    /// The data was written by an incompatible (e.g. newer major) version.
    UnsupportedVersion(String),
}

impl fmt::Display for RepositoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => write!(f, "file not found"),
            Self::Io(e) => write!(f, "could not read or write the file: {e}"),
            Self::Invalid(e) => write!(f, "the file is damaged or invalid: {e}"),
            Self::UnsupportedVersion(v) => {
                write!(f, "the file was written by an incompatible version ({v})")
            }
        }
    }
}

impl std::error::Error for RepositoryError {}

/// Creates new, unique ids (random UUIDs in production, a counter in tests).
pub trait IdGenerator {
    /// A new id that has never been returned before.
    fn next_id(&mut self) -> u128;
}

/// Deterministic [`IdGenerator`] counting up from 1. For tests and tools.
#[derive(Debug, Default)]
pub struct SequentialIdGenerator {
    last: u128,
}

impl IdGenerator for SequentialIdGenerator {
    fn next_id(&mut self) -> u128 {
        self.last += 1;
        self.last
    }
}

/// Everything the viewport needs to draw one frame.
#[derive(Debug, Clone, Copy)]
pub struct ViewportFrame<'a> {
    /// The scene to draw.
    pub scene: &'a Scene,
    /// Identifies the scene state: (document generation, editor revision).
    /// Unchanged means nothing in the scene changed since the last frame.
    pub scene_state: (u64, u64),
    /// Selected objects (drawn with an outline).
    pub selection: &'a [ObjectId],
    /// Changes whenever the selection changes.
    pub selection_state: u64,
    /// Current view.
    pub camera: Camera,
    /// Viewport size in logical pixels.
    pub size: Point,
    /// Viewport rectangle in physical pixels: x, y (from the bottom-left of
    /// the window, OpenGL convention), width, height.
    pub rect_px: [i32; 4],
}

/// Draws the map (implemented by `mapsloth-render`). The UI owns the GPU
/// context and calls these methods while it is current.
///
/// The context hand-off is OpenGL-specific by design (ADR-0014).
pub trait Viewport {
    /// The GPU context exists. `get_proc_address` resolves OpenGL functions.
    fn init(&mut self, get_proc_address: &dyn Fn(&CStr) -> *const c_void) -> Result<(), String>;

    /// Draws one frame into `frame.rect_px` of the current framebuffer.
    fn render(&mut self, frame: &ViewportFrame);

    /// The GPU context is about to go away; release GPU resources.
    fn release(&mut self);
}
