//! UI parity (ADR-0099), the part `xtask parity` scans: every `Intent`
//! variant is sent by each UI, and every field of the session's view
//! state is read by it, unless `ui-parity.toml` declares the difference
//! (with a platform and a reason). The desktop is scanned in Rust, the
//! Android app in Kotlin, through UniFFI's names (`Intent.FitView`,
//! `.widthPx`). Until Android has caught up (end of phase 4), what it
//! lacks today is a frozen backlog that may only shrink (ADR-0107).
//! Semantic element ids join with the scenario runners.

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
    /// `Intent::<Variant>` for every intent, `Event::<Variant>` for every
    /// event (each UI sends the intents and handles the events).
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

/// The files ending in `ext` under `dir` (not recursing into `skip` names).
fn sources(dir: &Path, skip: &[&str], ext: &str) -> Vec<PathBuf> {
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
            out.extend(sources(&path, skip, ext));
        } else if name.ends_with(ext) {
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
/// files left out, `ffi.rs`, whose UniFFI mirrors of other crates' types
/// aren't the session's view state, and `scenario.rs`, the scenario
/// tests' format).
pub fn contract(session: &Path) -> Contract {
    let mut c = Contract::default();
    for file in sources(session, &[], ".rs") {
        let name = file.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name.ends_with("_tests.rs")
            || name == "tests.rs"
            || name == "ffi.rs"
            || name == "scenario.rs"
        {
            continue;
        }
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        for kind in ["Intent", "Event"] {
            let Some(at) = text.find(&format!("pub enum {kind} {{")) else {
                continue;
            };
            for line in top_level_lines(block(&text, at)) {
                let word: String = line
                    .trim()
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect();
                if is_ident(&word) && word.chars().next().is_some_and(char::is_uppercase) {
                    c.intents.insert(format!("{kind}::{word}"));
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

/// Whether `needle` occurs in `text` as a whole name (not followed by more
/// of an identifier).
fn uses(text: &str, needle: &str) -> bool {
    text.match_indices(needle).any(|(i, _)| {
        let after = text[i + needle.len()..].chars().next();
        !after.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

fn joined(files: &[PathBuf]) -> String {
    files
        .iter()
        .filter_map(|f| fs::read_to_string(f).ok())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The items of `contract` that the Rust UI in `ui` doesn't use: intents
/// it never sends, view-state fields it never reads.
pub fn missing(contract: &Contract, ui: &Path, skip: &[&str]) -> Vec<String> {
    let text = joined(&sources(ui, skip, ".rs"));
    let mut out: Vec<String> = contract
        .intents
        .iter()
        .filter(|i| !uses(&text, i))
        .cloned()
        .collect();
    for item in &contract.fields {
        let field = item.split('.').nth(1).unwrap_or_default();
        let read = uses(&text, &format!(".{field}"))
            || uses(&text, &format!("{field}:"))
            || uses(&text, &format!("{field},"))
            || uses(&text, &format!("{field} }}"));
        if !read {
            out.push(item.clone());
        }
    }
    out
}

/// A Rust field's name in UniFFI's Kotlin: `width_px` is `widthPx`.
fn camel(snake: &str) -> String {
    let mut out = String::new();
    let mut upper = false;
    for c in snake.chars() {
        if c == '_' {
            upper = true;
        } else if upper {
            out.extend(c.to_uppercase());
            upper = false;
        } else {
            out.push(c);
        }
    }
    out
}

/// The items of `contract` that the Kotlin UI in `ui` doesn't use:
/// `Intent.<Variant>` never written, `.<field>` never read. With `typed`,
/// a field counts only where its file imports the field's type from the
/// generated bindings (`import uniffi.mapsloth_session.<Type>`): names like
/// `.id` are everywhere, and Kotlin has no compile-time check for fields.
pub fn missing_kotlin(contract: &Contract, ui: &Path, typed: bool) -> Vec<String> {
    let files: Vec<String> = sources(ui, &[], ".kt")
        .iter()
        .filter_map(|f| fs::read_to_string(f).ok())
        .collect();
    let text = files.join("\n");
    let mut out: Vec<String> = contract
        .intents
        .iter()
        .filter(|i| !uses(&text, &i.replace("::", ".")))
        .cloned()
        .collect();
    for item in &contract.fields {
        let (ty, field) = item.split_once('.').unwrap_or_default();
        let field = format!(".{}", camel(field));
        let read = if typed {
            let import = format!("import uniffi.mapsloth_session.{ty}");
            files.iter().any(|f| uses(f, &import) && uses(f, &field))
        } else {
            uses(&text, &field)
        };
        if !read {
            out.push(item.clone());
        }
    }
    out
}

/// What `ui-parity.toml` declares.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Declared {
    /// The allowed differences (`[[difference]]` tables).
    pub differences: Vec<Difference>,
    /// What Android lacks while it catches up (`[android-backlog]`, its
    /// `items`); `None` when the file has no backlog.
    pub backlog: Option<Vec<String>>,
}

type Open = (Option<String>, Option<String>, Option<String>);

fn finish(d: Option<Open>, out: &mut Vec<Difference>) -> Result<(), String> {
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
}

fn quoted(value: &str) -> String {
    value
        .trim()
        .trim_end_matches(',')
        .trim()
        .trim_matches('"')
        .to_string()
}

/// Reads `ui-parity.toml`: `[[difference]]` tables with `item`, `platform`
/// and `reason`, and at most one `[android-backlog]` with an `items` list
/// (one quoted item per line).
pub fn declarations(text: &str) -> Result<Declared, String> {
    let mut declared = Declared::default();
    let mut current: Option<Open> = None;
    // In `[android-backlog]`; inside its `items = [` list.
    let mut in_backlog = false;
    let mut in_items = false;
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if in_items {
            if line == "]" {
                in_items = false;
            } else if let Some(items) = declared.backlog.as_mut() {
                items.push(quoted(line));
            }
            continue;
        }
        if line == "[[difference]]" {
            finish(current.take(), &mut declared.differences)?;
            current = Some((None, None, None));
            in_backlog = false;
            continue;
        }
        if line == "[android-backlog]" {
            finish(current.take(), &mut declared.differences)?;
            if declared.backlog.is_some() {
                return Err("ui-parity.toml: one [android-backlog] only".into());
            }
            declared.backlog = Some(Vec::new());
            in_backlog = true;
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(format!("ui-parity.toml: can't read `{line}`"));
        };
        if in_backlog {
            match (key.trim(), value.trim()) {
                ("items", "[") => in_items = true,
                ("reason", _) => {}
                _ => {
                    return Err(format!(
                        "ui-parity.toml: can't read `{line}` in the backlog"
                    ));
                }
            }
            continue;
        }
        let value = quoted(value);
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
    if in_items {
        return Err("ui-parity.toml: the backlog's items list isn't closed".into());
    }
    finish(current, &mut declared.differences)?;
    Ok(declared)
}

/// Problems with what `declared` says about `platform`, which lacks
/// `missing`: undeclared gaps, and stale declarations (items not in
/// `unread`, the stricter reading of what it lacks).
fn problems_of(
    platform: &str,
    contract: &Contract,
    missing: &[String],
    unread: &[String],
    declared: &Declared,
    out: &mut Vec<String>,
) {
    let backlog: &[String] = match (platform, &declared.backlog) {
        ("android", Some(items)) => items,
        _ => &[],
    };
    let allowed = |item: &str| {
        backlog.iter().any(|b| b == item)
            || declared
                .differences
                .iter()
                .any(|d| d.item == item && d.platform == platform)
    };
    for item in missing.iter().filter(|item| !allowed(item)) {
        out.push(format!(
            "{platform}: {item} isn't used (build it in this UI too, or declare the difference in ui-parity.toml)"
        ));
    }
    let exists = |item: &str| contract.intents.contains(item) || contract.fields.contains(item);
    let declared_here = declared
        .differences
        .iter()
        .filter(|d| d.platform == platform)
        .map(|d| (d.item.as_str(), "difference"))
        .chain(backlog.iter().map(|b| (b.as_str(), "backlog entry")));
    for (item, what) in declared_here {
        if !exists(item) {
            out.push(format!(
                "ui-parity.toml: {item} isn't in the session any more: drop the {what}"
            ));
        } else if !unread.iter().any(|m| m == item) {
            out.push(format!(
                "ui-parity.toml: {platform} uses {item} now: drop the {what}"
            ));
        }
    }
}

/// The parity problems of the repository at `root`: items a UI lacks
/// without a declared difference, declarations that are stale (the item
/// exists in that UI, or doesn't exist at all), and Android backlog
/// entries that aren't in `base`'s backlog (the `ui-parity.toml` of the
/// branch merged into; `None` when it can't be read). The backlog only
/// shrinks; a base without one lets it be set up (ADR-0107).
pub fn check(root: &Path, base: Option<&str>) -> Result<Vec<String>, String> {
    let contract = contract(&root.join("crates/mapsloth-session/src"));
    let declared = match fs::read_to_string(root.join("ui-parity.toml")) {
        Ok(text) => declarations(&text)?,
        Err(_) => Declared::default(),
    };
    let desktop = missing(
        &contract,
        &root.join("crates/mapsloth-ui-slint/src"),
        &["window_tests.rs", "parity.rs"],
    );
    let kotlin = root.join("android/app/src/main/kotlin");
    // Gaps by name; a backlog entry is done only once its type's fields
    // are read where the type is named (ADR-0107).
    let android = missing_kotlin(&contract, &kotlin, false);
    let android_typed = missing_kotlin(&contract, &kotlin, true);
    let mut problems = Vec::new();
    problems_of(
        "desktop",
        &contract,
        &desktop,
        &desktop,
        &declared,
        &mut problems,
    );
    problems_of(
        "android",
        &contract,
        &android,
        &android_typed,
        &declared,
        &mut problems,
    );
    problems.extend(grown(&declared, base)?);
    if let Ok(text) = fs::read_to_string(root.join(KOTLIN_PARITY)) {
        problems.extend(labels_agree(&contract, &text, &declared));
    }
    problems.extend(unmarked(root));
    Ok(problems)
}

/// The scenario tests' elements (ADR-0108).
const ELEMENTS: &str = "crates/mapsloth-session/src/scenario.rs";
/// The desktop's scenario driver.
const DESKTOP_DRIVER: &str = "crates/mapsloth-scenarios/src/desktop.rs";

/// The semantic ids in the session's `ELEMENTS` (`id: "…"`).
pub fn element_ids(text: &str) -> Vec<String> {
    text.match_indices("id: \"")
        .filter_map(|(i, m)| {
            let rest = &text[i + m.len()..];
            rest.find('"').map(|end| rest[..end].to_string())
        })
        .collect()
}

/// Elements a UI doesn't mark: Compose without `testTag("<id>")` (or,
/// for tags set from data, a named argument `tag = "<id>"`), the desktop's
/// driver without an arm `"<id>" =>`.
pub fn unmarked_in(ids: &[String], kotlin: &str, desktop: &str) -> Vec<String> {
    let mut out = Vec::new();
    for id in ids {
        let tagged = kotlin.contains(&format!("testTag(\"{id}\")"))
            || kotlin.contains(&format!("tag = \"{id}\""));
        if !tagged {
            out.push(format!(
                "android: no element has testTag(\"{id}\") (ADR-0108)"
            ));
        }
        if !desktop.contains(&format!("\"{id}\" =>")) {
            out.push(format!(
                "desktop: the scenario driver can't address \"{id}\" ({DESKTOP_DRIVER}, ADR-0108)"
            ));
        }
    }
    out
}

fn unmarked(root: &Path) -> Vec<String> {
    let Ok(registry) = fs::read_to_string(root.join(ELEMENTS)) else {
        return Vec::new();
    };
    let kotlin = joined(&sources(
        &root.join("android/app/src/main/kotlin"),
        &[],
        ".kt",
    ));
    let desktop = fs::read_to_string(root.join(DESKTOP_DRIVER)).unwrap_or_default();
    unmarked_in(&element_ids(&registry), &kotlin, &desktop)
}

/// The Android app's exhaustive `when`s over intents and events.
const KOTLIN_PARITY: &str = "android/app/src/test/kotlin/app/mapsloth/Parity.kt";

/// The arms of `Parity.kt`: `Intent::Undo` for `Intent.Undo -> "label"`
/// (or `is Intent.Undo -> …`), with the label.
fn kotlin_arms(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            let line = line.strip_prefix("is ").unwrap_or(line);
            let (lhs, label) = line.split_once(" -> ")?;
            let (kind, variant) = lhs.split_once('.')?;
            if !matches!(kind, "Intent" | "Event") || !is_ident(variant) {
                return None;
            }
            Some((
                format!("{kind}::{variant}"),
                label.trim().trim_matches('"').into(),
            ))
        })
        .collect()
}

/// `Parity.kt` labels an arm "backlog" exactly for the intents and events
/// in the Android backlog, and names every one.
fn labels_agree(contract: &Contract, parity_kt: &str, declared: &Declared) -> Vec<String> {
    let arms = kotlin_arms(parity_kt);
    let backlog = declared.backlog.as_deref().unwrap_or_default();
    let mut out = Vec::new();
    for item in &contract.intents {
        let in_backlog = backlog.contains(item);
        match arms.iter().find(|(i, _)| i == item) {
            None => out.push(format!("{KOTLIN_PARITY}: {item} has no arm")),
            Some((_, label)) if (label == "backlog") != in_backlog => out.push(format!(
                "{KOTLIN_PARITY}: {item} is labelled \"{label}\", but it's {}in the Android backlog",
                if in_backlog { "" } else { "not " }
            )),
            Some(_) => {}
        }
    }
    out
}

/// Backlog entries that `base`'s backlog doesn't have.
fn grown(declared: &Declared, base: Option<&str>) -> Result<Vec<String>, String> {
    let (Some(items), Some(base)) = (&declared.backlog, base) else {
        return Ok(Vec::new());
    };
    let Some(before) = declarations(base)?.backlog else {
        return Ok(Vec::new());
    };
    Ok(items
        .iter()
        .filter(|item| !before.contains(item))
        .map(|item| {
            format!(
                "ui-parity.toml: {item} is new in the Android backlog, which only shrinks: build it on Android in this PR (ADR-0107)"
            )
        })
        .collect())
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
        assert_eq!(
            intents,
            [
                "Event::Saved",
                "Intent::Open",
                "Intent::Pick",
                "Intent::Undo"
            ]
        );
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
        let ok = declarations(
            "# allowed\n[[difference]]\nitem = \"Intent::Pick\"\nplatform = \"desktop\"\nreason = \"MCP only\"\n",
        )
        .unwrap();
        assert_eq!(ok.differences[0].item, "Intent::Pick");
        assert_eq!(ok.backlog, None);
        let missing_reason =
            declarations("[[difference]]\nitem = \"Intent::Pick\"\nplatform = \"desktop\"\n");
        assert!(missing_reason.is_err());
    }

    #[test]
    fn a_kotlin_ui_is_read_through_uniffi_names() {
        let c = contract(&fixture().join("session"));
        let loose = missing_kotlin(&c, &fixture().join("kotlin"), false);
        assert_eq!(
            loose,
            ["Event::Saved", "Intent::Undo"],
            "`.label` is read somewhere"
        );
        let typed = missing_kotlin(&c, &fixture().join("kotlin"), true);
        assert_eq!(
            typed,
            ["Event::Saved", "Intent::Undo", "Row.label"],
            "but not of a Row"
        );
        assert_eq!(camel("width_px"), "widthPx");
    }

    const BACKLOG: &str = "[[difference]]\nitem = \"Intent::Undo\"\nplatform = \"desktop\"\nreason = \"r\"\n\n[android-backlog]\nreason = \"catching up\"\nitems = [\n    \"Intent::Undo\",\n    \"Row.label\",\n]\n";

    #[test]
    fn the_backlog_is_read_after_the_differences() {
        let d = declarations(BACKLOG).unwrap();
        assert_eq!(d.differences.len(), 1);
        assert_eq!(
            d.backlog,
            Some(vec!["Intent::Undo".to_string(), "Row.label".to_string()])
        );
        assert!(declarations("[android-backlog]\nitems = [\n\"Intent::Undo\",\n").is_err());
    }

    #[test]
    fn the_backlog_only_shrinks() {
        let now = declarations(BACKLOG).unwrap();
        let smaller = "[android-backlog]\nitems = [\n    \"Intent::Undo\",\n]\n";
        let found = grown(&now, Some(smaller)).unwrap();
        assert_eq!(found.len(), 1);
        assert!(found[0].contains("Row.label is new"), "{found:?}");
        assert!(grown(&now, Some(BACKLOG)).unwrap().is_empty());
        assert!(
            grown(&now, Some("")).unwrap().is_empty(),
            "a base without a backlog lets it be set up"
        );
        let shrunk = declarations(smaller).unwrap();
        assert!(grown(&shrunk, Some(BACKLOG)).unwrap().is_empty());
    }

    #[test]
    fn the_kotlin_labels_follow_the_backlog() {
        let c = contract(&fixture().join("session"));
        let declared = declarations(BACKLOG).unwrap();
        let kt = "fun f(i: Intent) = when (i) {\n    is Event.Saved -> \"Screen.kt\"\n    is Intent.Open -> \"Screen.kt\"\n    is Intent.Pick -> \"backlog\"\n    Intent.Undo -> \"backlog\"\n}\n";
        assert_eq!(
            labels_agree(&c, kt, &declared),
            [
                "android/app/src/test/kotlin/app/mapsloth/Parity.kt: Intent::Pick is labelled \"backlog\", but it's not in the Android backlog"
            ]
        );
        let short = "    Intent.Undo -> \"backlog\"\n";
        assert_eq!(
            labels_agree(&c, short, &declared).len(),
            3,
            "Saved, Open and Pick lack arms"
        );
    }

    #[test]
    fn every_element_is_marked_in_both_uis() {
        let ids = element_ids(
            "Element { id: \"save\", kind: Kind::Action },\nElement { id: \"title\", kind: Kind::Text },\nElement { id: \"undo\" },",
        );
        assert_eq!(ids, ["save", "title", "undo"]);
        let kotlin = "Button(Modifier.testTag(\"save\"))\nAction(tag = \"undo\")";
        let desktop = "match id { \"title\" => get_title(), \"undo\" => undo(), }";
        assert_eq!(
            unmarked_in(&ids, kotlin, desktop),
            [
                "desktop: the scenario driver can't address \"save\" (crates/mapsloth-scenarios/src/desktop.rs, ADR-0108)",
                "android: no element has testTag(\"title\") (ADR-0108)",
            ]
        );
    }

    #[test]
    fn stale_backlog_entries_are_problems() {
        let c = contract(&fixture().join("session"));
        let declared = declarations(
            "[android-backlog]\nitems = [\n    \"Intent::Undo\",\n    \"Intent::Open\",\n    \"Intent::Gone\",\n]\n",
        )
        .unwrap();
        let missing = missing_kotlin(&c, &fixture().join("kotlin"), true);
        let mut out = Vec::new();
        problems_of("android", &c, &missing, &missing, &declared, &mut out);
        assert_eq!(
            out,
            [
                "android: Event::Saved isn't used (build it in this UI too, or declare the difference in ui-parity.toml)",
                "android: Row.label isn't used (build it in this UI too, or declare the difference in ui-parity.toml)",
                "ui-parity.toml: android uses Intent::Open now: drop the backlog entry",
                "ui-parity.toml: Intent::Gone isn't in the session any more: drop the backlog entry",
            ]
        );
    }
}
