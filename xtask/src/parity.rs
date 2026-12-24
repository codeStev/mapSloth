//! UI parity (ADR-0099), the part `xtask parity` scans: every `Intent`
//! variant is sent by each UI, and every field of the session's view
//! state is read by it, unless `ui-parity.toml` declares the difference
//! (with a platform and a reason). The desktop is scanned in Rust, the
//! Android app in Kotlin, through UniFFI's names (`Intent.FitView`,
//! `.widthPx`). Until Android has caught up (end of phase 4), what it
//! lacks today is a frozen backlog that may only shrink (ADR-0107).
//! Semantic element ids join with the scenario runners. The tool panels'
//! widgets and events, the session's queries and the Android bridge are
//! scanned too, and no UI reads the map's elements itself (ADR-0113).

use std::{
    collections::{BTreeMap, BTreeSet},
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
    /// `Session::<method>` for every public method of the session: what
    /// one UI asks, the other asks too (ADR-0113).
    pub queries: BTreeSet<String>,
    /// The queries each query asks itself.
    asks: BTreeMap<String, BTreeSet<String>>,
}

impl Contract {
    fn has(&self, item: &str) -> bool {
        [&self.intents, &self.fields, &self.queries]
            .iter()
            .any(|items| items.contains(item))
    }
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
    /// The UI uses the item, but not as the other one does (`partial =
    /// true`, ADR-0113).
    pub partial: bool,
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
    let mut bodies = Vec::new();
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
            c.intents.extend(variants(&text, kind));
        }
        for (name, fields) in structs(&text) {
            if !INPUTS.contains(&name.as_str()) {
                c.fields.extend(fields);
            }
        }
        for (query, body) in methods(&text, "Session") {
            bodies.push((query.clone(), body));
            c.queries.insert(query);
        }
    }
    for (query, body) in bodies {
        let asked = c
            .queries
            .iter()
            .filter(|other| uses(&body, &format!("self.{}", method(other))))
            .cloned()
            .collect();
        c.asks.insert(query, asked);
    }
    c
}

/// The method's name in `<Type>::<method>`.
fn method(item: &str) -> &str {
    item.rsplit(':').next().unwrap_or_default()
}

/// The identifier `text` starts with.
fn word(text: &str) -> String {
    text.chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect()
}

/// `<kind>::<Variant>` for the variants of `pub enum <kind>` in `text`.
fn variants(text: &str, kind: &str) -> Vec<String> {
    let Some(at) = text.find(&format!("pub enum {kind} {{")) else {
        return Vec::new();
    };
    top_level_lines(block(text, at))
        .into_iter()
        .map(|line| word(line.trim()))
        .filter(|w| is_ident(w) && w.starts_with(char::is_uppercase))
        .map(|w| format!("{kind}::{w}"))
        .collect()
}

/// Every top-level `pub struct` with fields in `text`: its name and
/// `<Struct>.<field>` for each public one.
fn structs(text: &str) -> Vec<(String, Vec<String>)> {
    const START: &str = "\npub struct ";
    text.match_indices(START)
        .filter_map(|(i, _)| {
            let at = i + START.len();
            let name = word(&text[at..]);
            if !text[at + name.len()..].trim_start().starts_with('{') {
                return None;
            }
            let fields = top_level_lines(block(text, at))
                .into_iter()
                .filter_map(|line| line.trim().strip_prefix("pub "))
                .map(word)
                .filter(|f| is_ident(f))
                .map(|f| format!("{name}.{f}"))
                .collect();
            Some((name, fields))
        })
        .collect()
}

/// `<ty>::<method>` and its body for the public methods in the `impl <ty>`
/// blocks of `text` (constructors, which take no `self`, left out).
fn methods(text: &str, ty: &str) -> Vec<(String, String)> {
    let start = format!("\nimpl {ty} {{");
    let mut out = Vec::new();
    for (i, _) in text.match_indices(&start) {
        let body = block(text, i);
        for (at, m) in body.match_indices("\n    pub fn ") {
            let rest = &body[at + m.len()..];
            let takes = rest.split(')').next().unwrap_or_default();
            if takes.contains("self") {
                out.push((format!("{ty}::{}", word(rest)), block(rest, 0).into()));
            }
        }
    }
    out
}

/// The tool panels and overlays every UI draws (ADR-0036), from the plugin
/// API's `tool.rs`: what there is to draw and to send back.
fn panels(tool: &str, c: &mut Contract) {
    for kind in ["PanelEvent", "Widget", "Shape", "Cursor"] {
        c.intents.extend(variants(tool, kind));
    }
    for (name, fields) in structs(tool) {
        if ["Panel", "AssetItem", "ListRow", "Style"].contains(&name.as_str()) {
            c.fields.extend(fields);
        }
    }
    // The widgets' own fields, by name: `Widget.removable`.
    if let Some(at) = tool.find("pub enum Widget {") {
        for line in block(tool, at).lines() {
            let line = line.trim();
            let field = word(line);
            if field.starts_with(char::is_lowercase) && line[field.len()..].starts_with(':') {
                c.fields.insert(format!("Widget.{field}"));
            }
        }
    }
}

/// Bridge structs Kotlin fills in rather than reads.
const BRIDGE_INPUTS: &[&str] = &["Dirs", "Frame"];

/// What the Android bridge in `dir` offers Kotlin and Kotlin doesn't use:
/// its functions (`MapSloth::<function>`) and its records' fields.
fn unused_bridge(dir: &Path, kotlin: &str) -> (Contract, Vec<String>) {
    let mut c = Contract::default();
    for file in sources(dir, &[], ".rs") {
        let text = fs::read_to_string(&file).unwrap_or_default();
        let offered = methods(&text, "MapSloth").into_iter().map(|(name, _)| name);
        c.queries.extend(offered);
        for (name, fields) in structs(&text) {
            if !BRIDGE_INPUTS.contains(&name.as_str()) {
                c.fields.extend(fields);
            }
        }
    }
    let unused = c
        .queries
        .iter()
        .chain(&c.fields)
        .filter(|item| {
            let name = item.rsplit(['.', ':']).next().unwrap_or_default();
            !uses(kotlin, &format!(".{}", camel(name)))
        })
        .cloned()
        .collect();
    (c, unused)
}

/// The queries only the other UI asks: `Session::x` that `there` calls
/// and `here` doesn't, nor any query it calls. What neither asks is for
/// services and tests.
fn unasked(contract: &Contract, here: &str, there: &str) -> Vec<String> {
    let mut asked = BTreeSet::new();
    let mut next: Vec<&String> = contract
        .queries
        .iter()
        .filter(|q| calls(here, method(q)))
        .collect();
    while let Some(query) = next.pop() {
        if asked.insert(query) {
            next.extend(contract.asks.get(query).into_iter().flatten());
        }
    }
    contract
        .queries
        .iter()
        .filter(|q| calls(there, method(q)) && !asked.contains(q))
        .cloned()
        .collect()
}

/// Whether `text` calls (or names) method `name`.
fn calls(text: &str, name: &str) -> bool {
    uses(text, &format!(".{name}")) || uses(text, &format!("::{name}"))
}

/// What a UI may read off the scene itself: facts about the map as a whole.
const FACTS_OF_THE_MAP: &[&str] = &["size", "grid", "darkness", "level"];

/// Files of the UI in `ui` that read more off the scene than those facts
/// instead of asking the session: a mark built there is one the other UI
/// can't have (ADR-0113).
fn reads_the_map(ui: &Path, skip: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for file in sources(ui, skip, ".rs") {
        let text = fs::read_to_string(&file).unwrap_or_default();
        // Chains over several lines read as one.
        let text: String = without_tests(&text).split_whitespace().collect();
        if !text.contains(".scene()") {
            continue;
        }
        let mut read = BTreeSet::new();
        for (i, by) in text.match_indices(".scene()") {
            let rest = &text[i + by.len()..];
            match rest.strip_prefix('.') {
                Some(rest) => read.insert(word(rest)),
                // `let scene = ….scene();`: what is read off it is below.
                None if rest.starts_with(';') => false,
                None => read.insert("elements (it is handed on)".into()),
            };
        }
        for (i, by) in text.match_indices("scene.") {
            read.insert(word(&text[i + by.len()..]));
        }
        let name = file.file_name().and_then(|n| n.to_str()).unwrap_or("");
        for what in read
            .iter()
            .filter(|w| !FACTS_OF_THE_MAP.contains(&w.as_str()))
        {
            out.push(format!(
                "{name}: reads the scene's {what} itself: let the session say what to show, for both UIs (ADR-0113)"
            ));
        }
    }
    out
}

/// Whether `text` uses `item` other than as a pattern: `Kind::Variant {
/// id, .. }` only looks at one.
fn makes(text: &str, item: &str) -> bool {
    text.match_indices(item).any(|(i, _)| {
        let rest = &text[i + item.len()..];
        if rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_') {
            return false;
        }
        let body = match rest.trim_start().strip_prefix('{') {
            Some(body) => body.split('}').next().unwrap_or_default(),
            None => "",
        };
        !body.trim_end().ends_with("..")
    })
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
        .map(|text| without_tests(&text).to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

/// A Rust file without its test module (`mod tests { … }` at its end).
fn without_tests(text: &str) -> &str {
    text.split("#[cfg(test)]\nmod tests {")
        .next()
        .unwrap_or_default()
}

/// The items of `contract` that the Rust UI in `ui` doesn't use: intents
/// it never sends, view-state fields it never reads.
pub fn missing(contract: &Contract, ui: &Path, skip: &[&str]) -> Vec<String> {
    let text = joined(&sources(ui, skip, ".rs"));
    let mut out: Vec<String> = contract
        .intents
        .iter()
        .filter(|i| {
            // Panel events are the UI's to send; matching on one isn't.
            if i.starts_with("PanelEvent::") {
                !makes(&text, i)
            } else {
                !uses(&text, i)
            }
        })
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

/// What the Kotlin mirror calls a variant otherwise (`List` would hide
/// Kotlin's own).
const RENAMED: &[(&str, &str)] = &[("Widget::List", "Widget::Rows")];

/// Whether Kotlin `text` names `Kind::Variant` as UniFFI does: `Kind.Variant`,
/// or `Kind.VARIANT` in an enum without data.
fn names_variant(text: &str, item: &str) -> bool {
    let item = RENAMED
        .iter()
        .find(|(rust, _)| *rust == item)
        .map_or(item, |(_, kotlin)| kotlin);
    let (kind, variant) = item.split_once("::").unwrap_or_default();
    let mut constant = String::new();
    for c in variant.chars() {
        if c.is_ascii_uppercase() && !constant.is_empty() {
            constant.push('_');
        }
        constant.push(c.to_ascii_uppercase());
    }
    uses(text, &format!("{kind}.{variant}")) || uses(text, &format!("{kind}.{constant}"))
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
        .filter(|i| !names_variant(&text, i))
        .cloned()
        .collect();
    for item in &contract.fields {
        let (ty, field) = item.split_once('.').unwrap_or_default();
        let field = format!(".{}", camel(field));
        let read = if typed {
            // The session's own types and its mirrors of the plugin API's.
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

/// A `[[difference]]` table being read.
#[derive(Default)]
struct Open {
    item: Option<String>,
    platform: Option<String>,
    reason: Option<String>,
    partial: bool,
}

fn finish(d: Option<Open>, out: &mut Vec<Difference>) -> Result<(), String> {
    if let Some(d) = d {
        match (d.item, d.platform, d.reason) {
            (Some(item), Some(platform), Some(reason)) if !reason.trim().is_empty() => {
                out.push(Difference {
                    item,
                    platform,
                    reason,
                    partial: d.partial,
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
            current = Some(Open::default());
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
            "item" => d.item = Some(value),
            "platform" => d.platform = Some(value),
            "reason" => d.reason = Some(value),
            "partial" => d.partial = value == "true",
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
                .any(|d| d.item == item && d.platform == platform && !d.partial)
    };
    for item in missing.iter().filter(|item| !allowed(item)) {
        out.push(format!(
            "{platform}: {item} isn't used (build it in this UI too, or declare the difference in ui-parity.toml)"
        ));
    }
    let declared_here = declared
        .differences
        .iter()
        .filter(|d| d.platform == platform)
        .map(|d| (d.item.as_str(), "difference", d.partial))
        .chain(backlog.iter().map(|b| (b.as_str(), "backlog entry", false)));
    for (item, what, partial) in declared_here {
        if !contract.has(item) {
            out.push(format!(
                "ui-parity.toml: {item} isn't in the session any more: drop the {what}"
            ));
        } else if !partial && !unread.iter().any(|m| m == item) {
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
    let mut contract = contract(&root.join("crates/mapsloth-session/src"));
    let tool = root.join("crates/mapsloth-plugin-api/src/tool.rs");
    panels(&fs::read_to_string(tool).unwrap_or_default(), &mut contract);
    let declared = match fs::read_to_string(root.join("ui-parity.toml")) {
        Ok(text) => declarations(&text)?,
        Err(_) => Declared::default(),
    };
    let slint = root.join("crates/mapsloth-ui-slint/src");
    let bridge = root.join("crates/mapsloth-android/src");
    // Tests, test support and the exhaustiveness module aren't the UI.
    let skip = ["window_tests.rs", "parity.rs", "testing.rs"];
    let mut desktop = missing(&contract, &slint, &skip);
    let kotlin = root.join("android/app/src/main/kotlin");
    // Gaps by name; a backlog entry is done only once its type's fields
    // are read where the type is named (ADR-0107).
    let mut android = missing_kotlin(&contract, &kotlin, false);
    let mut android_typed = missing_kotlin(&contract, &kotlin, true);
    // The session's queries: the bridge asks them for Kotlin.
    let asks = joined(&sources(&slint, &skip, ".rs"));
    let bridge_asks = joined(&sources(&bridge, &[], ".rs"));
    desktop.extend(unasked(&contract, &asks, &bridge_asks));
    let unasked = unasked(&contract, &bridge_asks, &asks);
    let (offered, unused) = unused_bridge(&bridge, &joined(&sources(&kotlin, &[], ".kt")));
    for list in [&mut android, &mut android_typed] {
        list.extend(unasked.iter().chain(&unused).cloned());
    }
    let mut problems = reads_the_map(&slint, &skip);
    problems.extend(reads_the_map(&bridge, &[]));
    problems_of(
        "desktop",
        &contract,
        &desktop,
        &desktop,
        &declared,
        &mut problems,
    );
    contract.fields.extend(offered.fields);
    contract.queries.extend(offered.queries);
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
    let named = |i: &&String| i.starts_with("Intent::") || i.starts_with("Event::");
    for item in contract.intents.iter().filter(named) {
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

    const TOOL: &str = "
pub struct AssetItem {
    pub adds: bool,
}

pub struct Click {
    pub start: Point,
}

pub enum Widget {
    /// A list.
    List {
        /// Its rows.
        rows: Vec<Row>,
    },
    Assets {
        removable: bool,
    },
}

pub enum PanelEvent {
    Remove { id: String },
}

pub enum Cursor {
    Default,
}
";

    #[test]
    fn the_panels_are_part_of_the_contract() {
        let mut c = Contract::default();
        panels(TOOL, &mut c);
        let intents: Vec<&str> = c.intents.iter().map(String::as_str).collect();
        assert_eq!(
            intents,
            [
                "Cursor::Default",
                "PanelEvent::Remove",
                "Widget::Assets",
                "Widget::List"
            ]
        );
        let fields: Vec<&str> = c.fields.iter().map(String::as_str).collect();
        assert_eq!(
            fields,
            ["AssetItem.adds", "Widget.removable", "Widget.rows"],
            "a click isn't shown"
        );
    }

    #[test]
    fn matching_on_a_panel_event_is_not_sending_it() {
        let item = "PanelEvent::Remove";
        assert!(!makes("if let PanelEvent::Remove { id, .. } = e {}", item));
        assert!(!makes("PanelEvent::RemoveAll { id }", item));
        assert!(makes("send(PanelEvent::Remove { id, index: 0 })", item));
        assert!(names_variant("Cursor.DEFAULT ->", "Cursor::Default"));
        assert!(names_variant("is Widget.Rows ->", "Widget::List"));
        assert!(!names_variant("Cursor.CROSSHAIR ->", "Cursor::Default"));
    }

    #[test]
    fn what_one_ui_asks_the_session_the_other_asks_too() {
        let c = contract(&fixture().join("session"));
        let queries: Vec<&str> = c.queries.iter().map(String::as_str).collect();
        assert_eq!(
            queries,
            ["Session::everything", "Session::marks", "Session::title"],
            "`new` asks nothing"
        );
        let desktop = "s.marks(); s.title();";
        assert_eq!(
            unasked(&c, "s.everything();", desktop),
            ["Session::title"],
            "`everything` asks for the marks"
        );
        assert!(unasked(&c, desktop, "").is_empty());
        assert_eq!(
            unasked(&c, desktop, "s.everything()"),
            ["Session::everything"]
        );
    }

    #[test]
    fn what_the_bridge_offers_is_used() {
        let (offered, unused) =
            unused_bridge(&fixture().join("bridge"), "session.noteMarks() + view.top");
        assert_eq!(offered.queries.len(), 2);
        assert_eq!(unused, ["MapSloth::file_view", "View.is_open"]);
    }

    #[test]
    fn a_ui_does_not_read_the_map_itself() {
        let found = reads_the_map(&fixture().join("ui"), &[]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with("lib.rs: reads the scene's notes itself"));
    }

    #[test]
    fn a_partial_difference_is_still_used() {
        let c = contract(&fixture().join("session"));
        let declare = |item: &str| {
            declarations(&format!(
                "[[difference]]\nitem = \"{item}\"\nplatform = \"desktop\"\npartial = true\nreason = \"less\"\n"
            ))
            .unwrap()
        };
        let lacks = ["Intent::Pick".to_string()];
        let mut out = Vec::new();
        problems_of("desktop", &c, &[], &[], &declare("Intent::Open"), &mut out);
        assert!(out.is_empty(), "{out:?}");
        problems_of(
            "desktop",
            &c,
            &lacks,
            &lacks,
            &declare("Intent::Pick"),
            &mut out,
        );
        assert_eq!(out.len(), 1, "nothing partial about lacking it: {out:?}");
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
