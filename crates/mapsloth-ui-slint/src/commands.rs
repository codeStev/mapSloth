//! The command palette (Ctrl+K, UI6, ADR-0059): find a tool, a command,
//! a stamp or an asset by name and run it. Matching is plain Rust
//! ([`rank`]); the window shows the rows and reports the one picked.

use std::sync::{Arc, Mutex, mpsc};

use mapsloth_application::{ports::AssetQuery, selection, wall_check};
use mapsloth_domain::scene::ContentHash;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{
    MainWindow, OpenLibrary, Shared, State, action, generated::CommandRow, hosted, refresh, vtt,
    with_state,
};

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
    /// Open the export dialog sending to this target (1 = the first link).
    Send(i32),
    /// Pick this stamp (its store key).
    Stamp(String),
    /// Pick this asset (like a click in the library).
    Asset(ContentHash),
    /// Change which objects are selected.
    Select(Pick),
}

/// Objects the palette selects (actions without a button, UI6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    /// The objects on the layer new objects go on.
    Layer,
    /// Every object showing an asset a selected object shows.
    SameAsset,
    /// The visible objects that aren't selected.
    Invert,
    /// Nothing.
    Nothing,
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
        ("Update in Foundry VTT", "Ctrl+Shift+U", "vtt-update"),
        ("VTT connections…", "relay and API key", "vtt-connections"),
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
    for (i, name) in (0..).zip(vtt::targets(s)).skip(1) {
        out.push(Entry::new(
            "Commands",
            format!("Send to {name}…"),
            "",
            Action::Send(i),
        ));
    }
    let switches = [
        ("Light preview", ui.get_light_preview(), "light-preview"),
        ("Levels below", ui.get_levels_below(), "levels-below"),
        ("Vision preview", ui.get_vision_preview(), "vision-preview"),
        ("Editor marks", ui.get_editor_marks(), "editor-marks"),
        ("Legend", ui.get_show_legend(), "legend"),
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
    let layer = s
        .session
        .document()
        .object_layer()
        .ok()
        .and_then(|id| {
            s.session
                .document()
                .scene()
                .layers
                .iter()
                .find(|l| l.id == id)
        })
        .map(|l| l.name.clone())
        .unwrap_or_default();
    let picks = [
        ("Select objects on this layer", layer, Pick::Layer),
        (
            "Select the same asset",
            "every object like the selected".to_string(),
            Pick::SameAsset,
        ),
        ("Invert the selection", "objects".to_string(), Pick::Invert),
        ("Select nothing", String::new(), Pick::Nothing),
    ];
    for (label, detail, pick) in picks {
        out.push(Entry::new("Commands", label, detail, Action::Select(pick)));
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
    let scene = s.session.document().scene();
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

/// Assets found for a search, waiting for the UI thread: the search's
/// generation and the entries.
type Found = Arc<Mutex<Option<(u64, Vec<Entry>)>>>;

/// Looks assets up on a background thread with its own library
/// connection, so typing never waits for the index. Only the newest
/// request counts; it posts `command-assets-ready` when done.
pub struct AssetLookup {
    requests: mpsc::Sender<(u64, String)>,
    found: Found,
}

impl AssetLookup {
    fn start(open_library: OpenLibrary, ui: &MainWindow) -> Self {
        let (requests, inbox) = mpsc::channel::<(u64, String)>();
        let found: Found = Arc::default();
        let (slot, weak) = (found.clone(), ui.as_weak());
        std::thread::spawn(move || {
            // Opened on the first lookup: most sessions never search assets
            // in the palette.
            let mut library = None;
            while let Ok(mut request) = inbox.recv() {
                while let Ok(newer) = inbox.try_recv() {
                    request = newer;
                }
                let (generation, text) = request;
                if library.is_none() {
                    library = open_library().ok();
                }
                let entries = library
                    .as_ref()
                    .and_then(|l| {
                        l.search(&AssetQuery {
                            text,
                            limit: ASSETS,
                            ..AssetQuery::default()
                        })
                        .ok()
                    })
                    .unwrap_or_default()
                    .into_iter()
                    .map(|a| Entry::new("Assets", a.name, a.pack, Action::Asset(a.hash)))
                    .collect();
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some((generation, entries));
                let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_command_assets_ready());
            }
        });
        Self { requests, found }
    }
}

/// The palette's state: what it searches and what it shows.
#[derive(Default)]
pub struct Palette {
    /// Commands and stamps, gathered when the palette opens.
    commands: Vec<Entry>,
    stamps: Vec<Entry>,
    shown: Vec<Entry>,
    /// The newest search; asset results of older ones are dropped.
    generation: u64,
    lookup: Option<AssetLookup>,
}

/// Shows `shown` as the palette's rows.
fn show_rows(ui: &MainWindow, shown: &[Entry]) {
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
}

/// Gathers what the palette searches (it opened).
fn opened(ui: &MainWindow, s: &mut State) {
    s.palette.commands = commands(ui, s);
    s.palette.stamps = stamps(s);
    search(ui, s, "");
}

/// Finds `query` in the commands and stamps and shows them at once;
/// assets follow when the lookup thread has them.
fn search(ui: &MainWindow, s: &mut State, query: &str) {
    let p = &mut s.palette;
    p.generation += 1;
    let mut shown: Vec<Entry> = rank(&p.commands, query, PER_GROUP)
        .into_iter()
        .cloned()
        .collect();
    let query = query.trim();
    if !query.is_empty() {
        shown.extend(rank(&p.stamps, query, PER_GROUP / 2).into_iter().cloned());
    }
    if query.chars().count() >= 2
        && let Some(lookup) = &p.lookup
    {
        let _ = lookup.requests.send((p.generation, query.to_string()));
    }
    show_rows(ui, &shown);
    ui.set_command_index(0);
    p.shown = shown;
}

/// Adds the assets found to the rows, if they are for the newest search.
fn assets_ready(ui: &MainWindow, s: &mut State) {
    let p = &mut s.palette;
    let Some(lookup) = &p.lookup else {
        return;
    };
    let found = lookup
        .found
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
    let Some((generation, entries)) = found else {
        return;
    };
    if generation != p.generation || entries.is_empty() {
        return;
    }
    p.shown.retain(|e| e.group != "Assets");
    p.shown.extend(entries);
    show_rows(ui, &p.shown);
}

/// Runs `entry`. Called without the state borrowed: most actions go
/// through window callbacks that borrow it themselves.
fn run(ui: &MainWindow, state: &Shared, entry: Entry) {
    match entry.action {
        Action::Tool(id) => ui.set_tool(id.into()),
        Action::Window(name) => ui.invoke_ui_command(name.into()),
        Action::Send(target) => ui.invoke_open_send(target),
        Action::Level(i) => ui.invoke_level_switched(i32::try_from(i).unwrap_or(0)),
        Action::Grid(i) => ui.invoke_grid_kind_changed(i),
        Action::Darkness(i) => ui.invoke_darkness_changed(i),
        Action::Asset(hash) => ui.invoke_pick_asset(hash.as_str().into()),
        Action::FixWalls => {
            let mut s = state.borrow_mut();
            let State {
                session, services, ..
            } = &mut *s;
            let status = match wall_check::fix_overlaps_on_every_level(
                session.document_mut().editor_mut(),
                services.ids.as_mut(),
            ) {
                Ok(0) => "No overlapping walls to fix".into(),
                Ok(n) => format!("Fixed {n} overlapping walls on every level"),
                Err(e) => format!("Could not fix the walls: {e}"),
            };
            s.status = status;
            refresh(ui, &s);
        }
        Action::Select(pick) => {
            let mut s = state.borrow_mut();
            let scene = s.session.document().scene();
            let ids = match pick {
                Pick::Layer => s
                    .session
                    .document()
                    .object_layer()
                    .map(|l| selection::on_layer(scene, l))
                    .unwrap_or_default(),
                Pick::SameAsset => selection::same_assets(scene, s.session.selection()),
                Pick::Invert => selection::inverted(scene, s.session.selection()),
                Pick::Nothing => Vec::new(),
            };
            if pick == Pick::SameAsset && s.session.selection().ids().is_empty() {
                s.status = "Select an object first; this selects every one like it".into();
            } else {
                if pick != Pick::Invert {
                    s.session.selection_mut().clear_element();
                }
                s.session.selection_mut().set(ids);
                s.status = s.session.selection_status();
            }
            refresh(ui, &s);
        }
        Action::Stamp(key) => {
            let mut s = state.borrow_mut();
            if !hosted::prefab_picked(ui, &mut s, &key) {
                s.status = "No tool stamps prefabs".into();
            }
            refresh(ui, &s);
        }
    }
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    ui.on_command_search(with_state(ui, state, |ui, s, text: SharedString| {
        search(ui, s, &text);
    }));
    ui.on_command_run({
        let (weak, state) = (ui.as_weak(), state.clone());
        move |index| {
            let Some(ui) = weak.upgrade() else { return };
            let index = usize::try_from(index).unwrap_or(usize::MAX);
            let entry = state.borrow().palette.shown.get(index).cloned();
            if let Some(entry) = entry {
                run(&ui, &state, entry);
            }
        }
    });
    ui.on_command_opened(action(ui, state, opened));
    ui.on_command_assets_ready(action(ui, state, assets_ready));
    let mut s = state.borrow_mut();
    s.palette.lookup = Some(AssetLookup::start(s.services.open_library.clone(), ui));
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
