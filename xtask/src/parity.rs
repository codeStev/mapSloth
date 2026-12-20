//! UI parity (ADR-0099), the part `xtask parity` scans: every `Intent`
//! variant is sent by each UI, and every field of the session's view
//! state is read by it, unless `ui-parity.toml` declares the difference
//! (with a platform and a reason). Semantic element ids and the Android
//! UI join when it exists.

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

/// Session structs the UIs fill in rather than read (inputs, ports).
const INPUTS: &[&str] = &[
    "Context",
    "ViewContext",
    "SessionPorts",
    "PrintForm",
    "SendForm",
    "ConnForm",
    "ViewSwitches",
    "PointerInput",
    "FrameInputs",
];

/// What the session offers the UIs.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Contract {
    /// `Intent::<Variant>` for every intent.
    pub intents: BTreeSet<String>,
    /// `<Struct>.<field>` for every public field of view state.
    pub fields: BTreeSet<String>,
}

/// A declared difference: `item` isn't in the UI of `platform`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    /// `Intent::<Variant>` or `<Struct>.<field>`.
    pub item: String,
    /// The UI without it: `desktop` or `android`.
    pub platform: String,
    /// Why.
    pub reason: String,
}

/// The `.rs` files under `dir` (not recursing into `skip` names).
fn sources(dir: &Path, skip: &[&str]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if skip.contains(&name) {
            continue;
        }
        if path.is_dir() {
            out.extend(sources(&path, skip));
        } else if name.ends_with(".rs") {
            out.push(path);
        }
    }
    out.sort();
    out
}

fn is_ident(word: &str) -> bool {
    word.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The text of the block starting at the first `{` after `start`.
fn block(text: &str, start: usize) -> &str {
    let Some(open) = text[start..].find('{').map(|i| start + i) else {
        return "";
    };
    let mut depth = 0;
    for (i, c) in text[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return &text[open + 1..open + i];
                }
            }
            _ => {}
        }
    }
    ""
}

/// Lines of `body` at its top nesting level.
fn top_level_lines(body: &str) -> Vec<&str> {
    let mut depth = 0i32;
    let mut out = Vec::new();
    for line in body.lines() {
        if depth == 0 {
            out.push(line);
        }
        for c in line.chars() {
            match c {
                '{' | '(' => depth += 1,
                '}' | ')' => depth -= 1,
                _ => {}
            }
        }
    }
    out
}

/// Reads the session's contract from its sources in `session` (test
/// files left out, and `ffi.rs`: its UniFFI mirrors of other crates'
/// types aren't the session's view state).
pub fn contract(session: &Path) -> Contract {
    let mut c = Contract::default();
    for file in sources(session, &[]) {
        let name = file.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name.ends_with("_tests.rs") || name == "tests.rs" || name == "ffi.rs" {
            continue;
        }
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        if let Some(at) = text.find("pub enum Intent {") {
            for line in top_level_lines(block(&text, at)) {
                let word: String = line
                    .trim()
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect();
                if is_ident(&word) && word.chars().next().is_some_and(char::is_uppercase) {
                    c.intents.insert(format!("Intent::{word}"));
                }
            }
        }
        let mut from = 0;
        while let Some(i) = text[from..].find("\npub struct ") {
            let at = from + i + "\npub struct ".len();
            from = at;
            let name: String = text[at..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if INPUTS.contains(&name.as_str()) {
                continue;
            }
            let rest = &text[at + name.len()..];
            if !rest.trim_start().starts_with('{') {
                continue;
            }
            for line in top_level_lines(block(&text, at)) {
                let Some(field) = line.trim().strip_prefix("pub ") else {
                    continue;
                };
                let field: String = field
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect();
                if is_ident(&field) {
                    c.fields.insert(format!("{name}.{field}"));
                }
            }
        }
    }
    c
}

/// The items of `contract` that the UI in `ui` doesn't use: intents it
/// never sends, view-state fields it never reads.
pub fn missing(contract: &Contract, ui: &Path, skip: &[&str]) -> Vec<String> {
    let text: String = sources(ui, skip)
        .iter()
        .filter_map(|f| fs::read_to_string(f).ok())
        .collect::<Vec<_>>()
        .join("\n");
    let used = |needle: &str| {
        text.match_indices(needle).any(|(i, _)| {
            let after = text[i + needle.len()..].chars().next();
            !after.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
        })
    };
    let mut out: Vec<String> = contract
        .intents
        .iter()
        .filter(|i| !used(i))
        .cloned()
        .collect();
    for item in &contract.fields {
        let field = item.split('.').nth(1).unwrap_or_default();
        let read = used(&format!(".{field}"))
            || used(&format!("{field}:"))
            || used(&format!("{field},"))
            || used(&format!("{field} }}"));
        if !read {
            out.push(item.clone());
        }
    }
    out
}

/// The differences declared in `ui-parity.toml` (`[[difference]]` tables
/// with `item`, `platform` and `reason`).
pub fn differences(text: &str) -> Result<Vec<Difference>, String> {
    let mut out = Vec::new();
    let mut current: Option<(Option<String>, Option<String>, Option<String>)> = None;
    let finish = |d: Option<(Option<String>, Option<String>, Option<String>)>,
                  out: &mut Vec<Difference>|
     -> Result<(), String> {
        if let Some((item, platform, reason)) = d {
            match (item, platform, reason) {
                (Some(item), Some(platform), Some(reason)) if !reason.trim().is_empty() => {
                    out.push(Difference {
                        item,
                        platform,
                        reason,
                    });
                }
                (item, _, _) => {
                    return Err(format!(
                        "ui-parity.toml: a difference needs item, platform and a reason ({})",
                        item.unwrap_or_default()
                    ));
                }
            }
        }
        Ok(())
    };
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line == "[[difference]]" {
            finish(current.take(), &mut out)?;
            current = Some((None, None, None));
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(format!("ui-parity.toml: can't read `{line}`"));
        };
        let value = value.trim().trim_matches('"').to_string();
        let Some(d) = current.as_mut() else {
            return Err(format!("ui-parity.toml: `{line}` outside a [[difference]]"));
        };
        match key.trim() {
            "item" => d.0 = Some(value),
            "platform" => d.1 = Some(value),
            "reason" => d.2 = Some(value),
            other => return Err(format!("ui-parity.toml: unknown key `{other}`")),
        }
    }
    finish(current, &mut out)?;
    Ok(out)
}

/// The parity problems of the repository at `root`: items a UI lacks
/// without a declared difference, and declared differences that are
/// stale (the item exists in that UI, or doesn't exist at all).
pub fn check(root: &Path) -> Result<Vec<String>, String> {
    let contract = contract(&root.join("crates/mapsloth-session/src"));
    let declared = match fs::read_to_string(root.join("ui-parity.toml")) {
        Ok(text) => differences(&text)?,
        Err(_) => Vec::new(),
    };
    let desktop = missing(
        &contract,
        &root.join("crates/mapsloth-ui-slint/src"),
        &["window_tests.rs", "parity.rs"],
    );
    let allowed = |item: &str| {
        declared
            .iter()
            .any(|d| d.item == item && d.platform == "desktop")
    };
    let mut problems: Vec<String> = desktop
        .iter()
        .filter(|item| !allowed(item))
        .map(|item| {
            format!("desktop: {item} isn't used (declare it in ui-parity.toml if that's intended)")
        })
        .collect();
    for d in declared.iter().filter(|d| d.platform == "desktop") {
        let exists = contract.intents.contains(&d.item) || contract.fields.contains(&d.item);
        if !exists {
            problems.push(format!(
                "ui-parity.toml: {} isn't in the session any more",
                d.item
            ));
        } else if !desktop.contains(&d.item) {
            problems.push(format!(
                "ui-parity.toml: the desktop uses {} now: drop the difference",
                d.item
            ));
        }
    }
    Ok(problems)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/parity")
    }

    #[test]
    fn the_contract_is_read_from_the_session() {
        let c = contract(&fixture().join("session"));
        let intents: Vec<&str> = c.intents.iter().map(String::as_str).collect();
        assert_eq!(intents, ["Intent::Open", "Intent::Pick", "Intent::Undo"]);
        let fields: Vec<&str> = c.fields.iter().map(String::as_str).collect();
        assert_eq!(fields, ["Row.label", "Row.shown"], "inputs are left out");
    }

    #[test]
    fn a_ui_lacking_an_intent_or_a_field_fails() {
        let c = contract(&fixture().join("session"));
        let found = missing(&c, &fixture().join("ui"), &[]);
        assert_eq!(found, ["Intent::Pick", "Row.shown"]);
    }

    #[test]
    fn declared_differences_need_a_reason() {
        let ok = differences(
            "# allowed\n[[difference]]\nitem = \"Intent::Pick\"\nplatform = \"desktop\"\nreason = \"MCP only\"\n",
        )
        .unwrap();
        assert_eq!(ok[0].item, "Intent::Pick");
        let missing_reason =
            differences("[[difference]]\nitem = \"Intent::Pick\"\nplatform = \"desktop\"\n");
        assert!(missing_reason.is_err());
    }
}
