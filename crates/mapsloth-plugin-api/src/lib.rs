//! Published plugin surface of MapSloth: Tool, Exporter, Importer, AssetSource.
//!
//! Built-in features implement these traits too (ADR-0007). Implementors are
//! named after the trait (`docs/architecture/naming.adl`). Methods are designed
//! with the milestones that use them.

/// An interactive editing tool (select, place, wall, …). Named `*Tool`.
pub trait Tool {}

/// Writes a scene to a target format (UVTT, Foundry, …). Named `*Exporter`.
pub trait Exporter {}

/// Reads external content (packs, maps) into MapSloth. Named `*Importer`.
pub trait Importer {}
