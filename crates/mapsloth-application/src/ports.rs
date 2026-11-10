//! Driven ports: traits the application needs, implemented by adapters.
//! Implementors are named after their port (`docs/architecture/naming.adl`).
//! Methods are designed with the milestones that use them.

use std::{fmt, path::Path};

use mapsloth_domain::scene::Scene;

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
