//! Minimal reading of ADL files: the `ASSERT` lines and the file hash.

use std::path::Path;

use sha2::{Digest, Sha256};

/// All `ASSERT(...)` lines of an ADL file (trimmed, in order), including
/// those inside `FOREACH ... END`.
pub fn asserts(adl: &str) -> Vec<String> {
    adl.lines()
        .map(str::trim)
        .filter(|l| l.starts_with("ASSERT("))
        .map(String::from)
        .collect()
}

/// The `ASSERT` lines a Kotlin rules file quotes as string literals, in
/// order (the Android app's ArchUnit rules, ADR-0104).
pub fn quoted_asserts(kotlin: &str) -> Vec<String> {
    kotlin
        .lines()
        .filter_map(|l| l.split_once("\"ASSERT("))
        .filter_map(|(_, rest)| rest.rsplit_once('"'))
        .map(|(inner, _)| format!("ASSERT({inner}"))
        .collect()
}

/// Lowercase hex SHA-256 of a file's text with line endings normalized to
/// LF, so the hash is the same on every platform and git `autocrlf` setting.
pub fn sha256_hex(path: &Path) -> std::io::Result<String> {
    let text = std::fs::read_to_string(path)?.replace("\r\n", "\n");
    Ok(Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// The `sha256=<hex>` value from a rules file's `// ADL: ...` header line.
pub fn header_hash(rules_source: &str) -> Option<&str> {
    let header = rules_source.lines().find(|l| l.starts_with("// ADL: "))?;
    header.split("sha256=").nth(1).map(str::trim)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_asserts_including_foreach() {
        let adl = "TYPE Structural\nASSERT(a)\nFOREACH $X IN Y DO\n   ASSERT($X b)\nEND\n";
        assert_eq!(asserts(adl), ["ASSERT(a)", "ASSERT($X b)"]);
    }

    #[test]
    fn finds_asserts_quoted_in_kotlin() {
        let kotlin = "AdlRule(\n    \"ASSERT(Ui has {A, B})\",\n    rule(\"x\"),\n)";
        assert_eq!(quoted_asserts(kotlin), ["ASSERT(Ui has {A, B})"]);
    }

    #[test]
    fn reads_header_hash() {
        assert_eq!(
            header_hash("// ADL: docs/x.adl sha256=abc\nfn f() {}"),
            Some("abc")
        );
        assert_eq!(header_hash("fn f() {}"), None);
    }
}
