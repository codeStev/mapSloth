//! The command palette (Ctrl+K, UI6, ADR-0059): find a tool, a command,
//! a stamp or an asset by name and run it. Matching is plain Rust
//! ([`rank`]); the window shows the rows and reports the one picked.

use mapsloth_application::{ports::AssetQuery, wall_check};
use mapsloth_domain::scene::ContentHash;
use slint::{ModelRc, SharedString, VecModel};

use crate::{MainWindow, Shared, State, action, generated::CommandRow, hosted, with_state};

/// Rows the palette shows at most per group.
const PER_GROUP: usize = 8;
/// Assets the palette looks up in the library.
const ASSETS: usize = 6;

/// What running an entry does.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Switch to the tool with this id.
    Tool(String),
    /// Something the window does itself (opens a dialog, flips a view
    /// switch): its name, handled by the window's `ui-command`.
    Window(&'static str),
    /// Switch to the level at this index (bottom first).
    Level(usize),
    /// Grid kind (menu order).
    Grid(i32),
    /// Darkness (menu order).
    Darkness(i32),
    /// Remove redundant overlapping walls on every level.
    FixWalls,
    /// Pick this stamp (its store key).
    Stamp(String),
    /// Pick this asset (like a click in the library).
    Asset(ContentHash),
}

/// One thing the palette can find.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// `Commands`, `Stamps` or `Assets`.
    pub group: &'static str,
    pub label: String,
    /// Small text after the label (a key, a state, a pack).
    pub detail: String,
    pub action: Action,
}

impl Entry {
    fn new(
        group: &'static str,
        label: impl Into<String>,
        detail: impl Into<String>,
        action: Action,
    ) -> Self {
        Self {
            group,
            label: label.into(),
            detail: detail.into(),
            action,
        }
    }
}

/// How well `query` matches `label` (higher is better), `None` if it
/// doesn't: every word of the query has to be in the label; words that
/// start a word of the label count more, a label starting with the whole
/// query most.
pub fn score(query: &str, label: &str) -> Option<u32> {
    let query = query.trim().to_lowercase();
    let label = label.to_lowercase();
    if query.is_empty() {
        return Some(0);
    }
    let words: Vec<&str> = label
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let mut total = 0;
    for q in query.split_whitespace() {
        if words.iter().any(|w| w.starts_with(q)) {
            total += 2;
        } else if label.contains(q) {
            total += 1;
        } else {
            return None;
        }
    }
    if label.starts_with(&query) {
        total += 5;
    }
    Some(total)
}

/// The entries matching `query`, best first (ties keep their order), at
/// most `limit`.
pub fn rank<'a>(entries: &'a [Entry], query: &str, limit: usize) -> Vec<&'a Entry> {
    let mut found: Vec<(u32, usize, &Entry)> = entries
        .iter()
        .enumerate()
        .filter_map(|(i, e)| score(query, &e.label).map(|s| (s, i, e)))
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    found.into_iter().take(limit).map(|(_, _, e)| e).collect()
}

/// The commands: tools, then what the menus do.
fn commands(ui: &MainWindow, s: &State) -> Vec<Entry> {
    let mut out = Vec::new();
    for (id, name, key) in hosted::tool_list(s) {
        out.push(Entry::new(
            "Commands",
            format!("{name} tool"),
            key,
            Action::Tool(id),
        ));
    }
    let on = |b: bool| if b { "on" } else { "off" };
    let window = [
        ("New map…", "Ctrl+N", "new-map"),
        ("Open…", "Ctrl+O", "open"),
        ("Save", "Ctrl+S", "save"),
        ("Save as…", "Ctrl+Shift+S", "save-as"),
        ("Export…", "", "export"),
        ("Ready for the VTT?", "checklist", "check"),
        ("Undo", "Ctrl+Z", "undo"),
        ("Redo", "Ctrl+Y", "redo"),
        ("Select all", "Ctrl+A", "select-all"),
        ("Copy", "Ctrl+C", "copy"),
        ("Cut", "Ctrl+X", "cut"),
        ("Paste", "Ctrl+V", "paste"),
        ("Delete the selection", "Delete", "delete"),
        ("Fit the map", "F", "fit"),
        ("Map size…", "", "map-size"),
        ("Add a level", "", "add-level"),
        ("Library: assets", "", "library-assets"),
        ("Library: stamps", "", "library-stamps"),
    ];
    for (label, detail, name) in window {
        out.push(Entry::new("Commands", label, detail, Action::Window(name)));
    }
    let switches = [
        ("Light preview", ui.get_light_preview(), "light-preview"),
        ("Levels below", ui.get_levels_below(), "levels-below"),
        ("Vision preview", ui.get_vision_preview(), "vision-preview"),
        ("Editor marks", ui.get_editor_marks(), "editor-marks"),
        ("Wall check", ui.get_wall_check(), "wall-check"),
        ("Snap to objects", ui.get_snap_objects(), "snap-objects"),
    ];
    for (label, state, name) in switches {
        out.push(Entry::new(
            "Commands",
            label,
            format!("{} – switch {}", on(state), on(!state)),
            Action::Window(name),
        ));
    }
    out.push(Entry::new(
        "Commands",
        "Fix overlapping walls",
        "every level",
        Action::FixWalls,
    ));
    let grids = [
        "Square",
        "Hex rows (pointy tops)",
        "Hex columns (flat tops)",
        "None",
    ];
    for (i, g) in (0..).zip(grids) {
        let current = if ui.get_grid_kind() == i {
            "current"
        } else {
            ""
        };
        out.push(Entry::new(
            "Commands",
            format!("Grid: {g}"),
            current,
            Action::Grid(i),
        ));
    }
    let darkness = ["Daylight", "Dusk", "Night", "Pitch dark"];
    for (i, d) in (0..).zip(darkness) {
        let current = if ui.get_darkness_index() == i {
            "current"
        } else {
            ""
        };
        out.push(Entry::new(
            "Commands",
            format!("Darkness: {d}"),
            current,
            Action::Darkness(i),
        ));
    }
    let scene = s.document.scene();
    for (i, l) in scene.levels().iter().enumerate() {
        let current = if l.id == scene.level.id {
            "current"
        } else {
            ""
        };
        out.push(Entry::new(
            "Commands",
            format!("Level: {}", l.name),
            current,
            Action::Level(i),
        ));
    }
    out
}

/// Stamps whose names match.
fn stamps(s: &State) -> Vec<Entry> {
    s.stamps
        .names()
        .into_iter()
        .map(|(key, name)| Entry::new("Stamps", name, "stamp it", Action::Stamp(key)))
        .collect()
}

/// Assets the library finds for `query` (its own ranking).
fn assets(s: &State, query: &str) -> Vec<Entry> {
    if query.trim().chars().count() < 2 {
        return Vec::new();
    }
    let found = s.assets.library.borrow().search(&AssetQuery {
        text: query.trim().to_string(),
        limit: ASSETS,
        ..AssetQuery::default()
    });
    found
        .unwrap_or_default()
        .into_iter()
        .map(|a| Entry::new("Assets", a.name, a.pack, Action::Asset(a.hash)))
        .collect()
}

/// The palette's state: what it shows.
#[derive(Default)]
pub struct Palette {
    shown: Vec<Entry>,
}

/// Finds `query` and shows the rows.
fn search(ui: &MainWindow, s: &mut State, query: &str) {
    let commands = commands(ui, s);
    let stamps = stamps(s);
    let mut shown: Vec<Entry> = rank(&commands, query, PER_GROUP)
        .into_iter()
        .cloned()
        .collect();
    if !query.trim().is_empty() {
        shown.extend(rank(&stamps, query, PER_GROUP / 2).into_iter().cloned());
        shown.extend(assets(s, query));
    }
    let rows: Vec<CommandRow> = shown
        .iter()
        .enumerate()
        .map(|(i, e)| CommandRow {
            head: i == 0 || shown[i - 1].group != e.group,
            group: e.group.into(),
            label: e.label.as_str().into(),
            detail: e.detail.as_str().into(),
        })
        .collect();
    ui.set_command_rows(ModelRc::new(VecModel::from(rows)));
    ui.set_command_index(0);
    s.palette.shown = shown;
}

/// Runs the shown entry `index`.
fn run(ui: &MainWindow, s: &mut State, index: usize) {
    let Some(entry) = s.palette.shown.get(index).cloned() else {
        return;
    };
    match entry.action {
        Action::Tool(id) => ui.set_tool(id.into()),
        Action::Window(name) => ui.invoke_ui_command(name.into()),
        Action::Level(i) => ui.invoke_level_switched(i32::try_from(i).unwrap_or(0)),
        Action::Grid(i) => ui.invoke_grid_kind_changed(i),
        Action::Darkness(i) => ui.invoke_darkness_changed(i),
        Action::FixWalls => {
            let State {
                document, services, ..
            } = s;
            s.status = match wall_check::fix_overlaps_on_every_level(
                document.editor_mut(),
                services.ids.as_mut(),
            ) {
                Ok(0) => "No overlapping walls to fix".into(),
                Ok(n) => format!("Fixed {n} overlapping walls on every level"),
                Err(e) => format!("Could not fix the walls: {e}"),
            };
        }
        Action::Stamp(key) => {
            if !hosted::prefab_picked(ui, s, &key) {
                s.status = "No tool stamps prefabs".into();
            }
        }
        Action::Asset(hash) => ui.invoke_pick_asset(hash.as_str().into()),
    }
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    ui.on_command_search(with_state(ui, state, |ui, s, text: SharedString| {
        search(ui, s, &text);
    }));
    ui.on_command_run(with_state(ui, state, |ui, s, index: i32| {
        run(ui, s, usize::try_from(index).unwrap_or(usize::MAX));
    }));
    ui.on_command_opened(action(ui, state, |ui, s| search(ui, s, "")));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(label: &str) -> Entry {
        Entry::new("Commands", label, "", Action::Window("x"))
    }

    #[test]
    fn words_must_all_match_and_word_starts_count_more() {
        assert_eq!(score("", "Wall tool"), Some(0));
        assert!(score("wal", "Wall tool").unwrap() > score("all", "Wall tool").unwrap());
        assert_eq!(score("wall door", "Wall tool"), None, "every word");
        assert_eq!(score("vis prev", "Vision preview"), Some(2 + 2));
        assert_eq!(
            score("vision p", "Vision preview"),
            Some(2 + 2 + 5),
            "starts the label"
        );
    }

    #[test]
    fn the_best_match_comes_first_and_ties_keep_their_order() {
        let all = [
            entry("Fix overlapping walls"),
            entry("Wall check"),
            entry("Wall tool"),
            entry("Darkness: Night"),
        ];
        let labels: Vec<&str> = rank(&all, "wall", 10)
            .iter()
            .map(|e| e.label.as_str())
            .collect();
        assert_eq!(labels, ["Wall check", "Wall tool", "Fix overlapping walls"]);
        assert_eq!(rank(&all, "", 2).len(), 2, "at most the limit");
        assert!(rank(&all, "stairs", 10).is_empty());
    }
}
