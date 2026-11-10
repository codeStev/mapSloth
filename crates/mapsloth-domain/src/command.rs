//! Invertible scene mutations (ADR-0006).

/// An invertible mutation of the scene. Every change to a scene goes through
/// a `Command` so it can be undone, redone and journaled.
///
/// Implementors are named `*Command` (`docs/architecture/naming.adl`).
/// The methods (apply/invert) are designed in milestone M1.
pub trait Command {}
