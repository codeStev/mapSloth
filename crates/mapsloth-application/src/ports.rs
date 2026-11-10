//! Driven ports: traits the application needs, implemented by adapters.
//! Implementors are named after their port (`docs/architecture/naming.adl`).
//! Methods are designed with the milestones that use them.

/// Loads and saves scenes (implemented by `mapsloth-adapter-file`).
pub trait SceneRepository {}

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
