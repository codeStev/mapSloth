//! Data the domain carries but doesn't interpret (ADR-0005).

/// File content the domain doesn't model yet (or ever), kept so saving writes
/// it back unchanged: unknown fields, `extensions`, and sections such as walls
/// before their milestone. Adapters fill and read it; the domain only moves
/// it along with its owner (e.g. through undo/redo).
///
/// A modelled field whose value in the file the domain doesn't know (e.g. a
/// door sound of a later version) stays in the data too, and is named here
/// by field, to be shown; setting the field forgets it, so the adapter
/// writes the new value instead (ADR-0089).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Opaque {
    data: String,
    unknown: Vec<(String, String)>,
}

impl Opaque {
    /// Wraps adapter-specific serialized data.
    pub fn new(data: impl Into<String>) -> Self {
        Self {
            data: data.into(),
            unknown: Vec::new(),
        }
    }

    /// The adapter-specific serialized data.
    pub fn as_str(&self) -> &str {
        &self.data
    }

    /// Whether there is nothing to preserve.
    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    /// Notes that `field`'s value in the file, `value`, is one the domain
    /// doesn't know (kept in the data).
    #[must_use]
    pub fn with_unknown(mut self, field: &str, value: impl Into<String>) -> Self {
        self.forget(field);
        self.unknown.push((field.to_string(), value.into()));
        self
    }

    /// The value of `field` the domain doesn't know, if the file had one
    /// and it wasn't set since.
    pub fn unknown(&self, field: &str) -> Option<&str> {
        self.unknown
            .iter()
            .find(|(f, _)| f == field)
            .map(|(_, v)| v.as_str())
    }

    /// Forgets `field`'s unknown value: the field was set.
    pub fn forget(&mut self, field: &str) {
        self.unknown.retain(|(f, _)| f != field);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_values_are_named_until_their_field_is_set() {
        let mut opaque = Opaque::new("{\"sounds\":{\"preset\":\"dragonGate\"}}")
            .with_unknown("sound", "dragonGate");
        assert_eq!(opaque.unknown("sound"), Some("dragonGate"));
        assert_eq!(opaque.unknown("animation"), None);
        opaque.forget("sound");
        assert_eq!(opaque.unknown("sound"), None);
        assert!(!opaque.is_empty(), "the data stays: the adapter decides");
    }
}
