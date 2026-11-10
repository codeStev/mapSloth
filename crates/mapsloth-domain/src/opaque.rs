//! Data the domain carries but doesn't interpret (ADR-0005).

/// File content the domain doesn't model yet (or ever), kept so saving writes
/// it back unchanged: unknown fields, `extensions`, and sections such as walls
/// before their milestone. Adapters fill and read it; the domain only moves
/// it along with its owner (e.g. through undo/redo).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Opaque(String);

impl Opaque {
    /// Wraps adapter-specific serialized data.
    pub fn new(data: impl Into<String>) -> Self {
        Self(data.into())
    }

    /// The adapter-specific serialized data.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether there is nothing to preserve.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}
