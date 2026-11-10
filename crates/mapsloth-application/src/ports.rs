//! Driven ports: traits the application needs, implemented by adapters.
//! Implementors are named after their port (`docs/architecture/naming.adl`).
//! Methods are designed with the milestones that use them.

/// Loads and saves scenes (implemented by `mapsloth-adapter-file`).
pub trait SceneRepository {}
