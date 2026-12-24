//! Schema versioning: accept 1.x.y, migrate older documents step by step.

use serde_json::Value;

use crate::FormatError;

/// Version written by this implementation.
pub const SCHEMA_VERSION: &str = "1.0.0";

/// One migration: upgrades a document from `from_major.from_minor` to the
/// next version. Empty while only 1.0 exists.
type Step = (u64, u64, fn(Value) -> Value);
const STEPS: &[Step] = &[];

fn parse(version: &str) -> Option<(u64, u64, u64)> {
    let mut parts = version.split('.').map(|p| p.parse::<u64>().ok());
    let v = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(v)
}

/// Checks `schemaVersion`; any 1.x.y is accepted. Returns major and minor.
pub fn check(doc: &Value) -> Result<(u64, u64), FormatError> {
    let version = doc
        .get("schemaVersion")
        .and_then(Value::as_str)
        .unwrap_or_default();
    match parse(version) {
        Some((1, minor, _)) => Ok((1, minor)),
        None if version.is_empty() => Err(FormatError::UnsupportedVersion("missing".into())),
        _ => Err(FormatError::UnsupportedVersion(version.to_string())),
    }
}

/// Checks `schemaVersion` and migrates the raw document to the current
/// schema. Any 1.x.y is accepted: newer minor versions only add fields,
/// which the DTOs keep losslessly.
pub fn migrate(mut doc: Value) -> Result<Value, FormatError> {
    let (major, mut minor) = check(&doc)?;
    for &(from_major, from_minor, step) in STEPS {
        if from_major == major && from_minor == minor {
            doc = step(doc);
            minor += 1;
        }
    }
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn accepts_any_1_x() {
        for v in ["1.0.0", "1.4.2", "1.0.17"] {
            assert!(migrate(json!({ "schemaVersion": v })).is_ok(), "{v}");
        }
    }

    #[test]
    fn rejects_other_majors_and_garbage() {
        for v in ["2.0.0", "0.9.0", "1.0", "one", "1.0.0.1", ""] {
            assert!(
                matches!(
                    migrate(json!({ "schemaVersion": v })),
                    Err(FormatError::UnsupportedVersion(_))
                ),
                "{v}"
            );
        }
        assert!(matches!(
            migrate(json!({})),
            Err(FormatError::UnsupportedVersion(_))
        ));
    }
}
