//! Test support for crates reading and writing the format (feature
//! `test-support`): a fixture map and comparing JSON by value.

use serde_json::Value;

/// A map using every part of the format, with fields this version doesn't
/// know (`map.json` of a `.slothmap`).
pub const SUNKEN_TEMPLE: &str = include_str!("../tests/fixtures/sunken-temple.json");

/// `v` with every number as a float, so numbers compare by value (`5` ==
/// `5.0`); serde_json keeps them apart.
pub fn normalize(v: Value) -> Value {
    match v {
        Value::Number(n) => n.as_f64().map_or(Value::Number(n), Value::from),
        Value::Array(a) => Value::Array(a.into_iter().map(normalize).collect()),
        Value::Object(o) => Value::Object(o.into_iter().map(|(k, v)| (k, normalize(v))).collect()),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn numbers_compare_by_value_at_any_depth() {
        assert_eq!(
            normalize(json!({ "a": [5, { "b": 2 }], "c": "5" })),
            normalize(json!({ "a": [5.0, { "b": 2.0 }], "c": "5" }))
        );
        assert_ne!(
            normalize(json!(5)),
            normalize(json!("5")),
            "strings stay strings"
        );
    }

    #[test]
    fn the_fixture_is_a_map_document() {
        let doc: crate::MapDocument = serde_json::from_str(SUNKEN_TEMPLE).unwrap();
        assert!(!doc.objects.is_empty());
    }
}
