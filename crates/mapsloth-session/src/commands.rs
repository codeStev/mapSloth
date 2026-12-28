//! The command registry (ADR-0098): every action with an id, a label, a
//! detail (its key or state) and whether it can run now, from which the
//! UIs build their menus, the command palette and app bars; and the
//! command palette (Ctrl+K, ADR-0059): commands, stamps and assets found
//! by name.

use std::sync::Arc;

use mapsloth_application::{ports::AssetQuery, selection};
use mapsloth_domain::scene::{ContentHash, GridKind};

use crate::{Context, DARKNESS, Event, Session, darkness_index};

/// Rows the palette shows at most per group.
const PER_GROUP: usize = 8;
/// Assets the palette looks up in the library.
const ASSETS: usize = 6;

/// What a command belongs to in the palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum CommandGroup {
    /// Tools and what the menus do.
    Commands,
    /// What mods add (ADR-0134).
    Mods,
    /// Saved stamps.
    Stamps,
    /// Assets of the library.
    Assets,
}

impl CommandGroup {
    /// Its heading.
    pub fn label(self) -> &'static str {
        match self {
            Self::Commands => "Commands",
            Self::Mods => "Mods",
            Self::Stamps => "Stamps",
            Self::Assets => "Assets",
        }
    }
}

/// A command.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Command {
    /// What [`Intent::RunCommand`](crate::Intent::RunCommand) names it by:
    /// `tool:<id>`, `level:<n>`, `grid:<n>`, `darkness:<n>`, `send:<n>`,
    /// `stamp:<key>`, `asset:<hash>`, `select:<pick>`, `collection:<what>`,
    /// `mod:<mod>:<command>`, `fix-walls`, or a
    /// window command's name.
    pub id: String,
    /// Where it belongs.
    pub group: CommandGroup,
    /// What it is called.
    pub label: String,
    /// Small text after it (its key, a state, a pack).
    pub detail: String,
    /// Whether it can run now.
    pub enabled: bool,
}

impl Command {
    fn new(id: impl Into<String>, label: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            group: CommandGroup::Commands,
            label: label.into(),
            detail: detail.into(),
            enabled: true,
        }
    }
}

/// The view switches the window keeps, for the commands that flip them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ViewSwitches {
    /// Light preview.
    pub light_preview: bool,
    /// Levels below.
    pub levels_below: bool,
    /// Vision preview.
    pub vision_preview: bool,
    /// Editor marks.
    pub editor_marks: bool,
    /// The legend.
    pub legend: bool,
    /// Wall check.
    pub wall_check: bool,
    /// Snapping to objects.
    pub snap_objects: bool,
}

/// Something to choose in the window's own menus (a theme, the density),
/// for the palette: picking it comes back as [`Event::WindowCommand`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct WindowChoice {
    /// The command's id, e.g. `theme:<id>`.
    pub id: String,
    /// What it is called, e.g. "Theme: Parchment".
    pub label: String,
    /// Whether it is the chosen one.
    pub current: bool,
}

/// A row of the palette.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct PaletteRow {
    /// The first row of its group (shows the heading).
    pub head: bool,
    /// Its group's heading.
    pub group: String,
    /// The command's label.
    pub label: String,
    /// Its detail.
    pub detail: String,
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

/// The commands matching `query`, best first (ties keep their order), at
/// most `limit`.
fn rank<'a>(commands: &'a [Command], query: &str, limit: usize) -> Vec<&'a Command> {
    let mut found: Vec<(u32, usize, &Command)> = commands
        .iter()
        .enumerate()
        .filter_map(|(i, c)| score(query, &c.label).map(|s| (s, i, c)))
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    found.into_iter().take(limit).map(|(_, _, c)| c).collect()
}

/// The palette's state.
#[derive(Default)]
pub(crate) struct Palette {
    /// Commands and stamps, gathered when the palette opens.
    commands: Vec<Command>,
    stamps: Vec<Command>,
    shown: Vec<Command>,
    /// The newest search; asset results of older ones are dropped.
    generation: u64,
    /// Counts up whenever the rows change.
    revision: u64,
}

/// The grid kinds in menu order, with their names.
pub const GRIDS: [(GridKind, &str); 4] = [
    (GridKind::Square, "Square"),
    (GridKind::HexRow, "Hex rows (pointy tops)"),
    (GridKind::HexColumn, "Hex columns (flat tops)"),
    (GridKind::None, "None"),
];

/// What the entries of [`DARKNESS`] are called.
pub const DARKNESS_NAMES: [&str; DARKNESS.len()] = ["Daylight", "Dusk", "Night", "Pitch dark"];

/// Commands the window does itself (dialogs, view switches): label, key
/// and name.
const WINDOW: [(&str, &str, &str); 24] = [
    ("New map…", "Ctrl+N", "new-map"),
    ("Open…", "Ctrl+O", "open"),
    ("Save", "Ctrl+S", "save"),
    ("Save as…", "Ctrl+Shift+S", "save-as"),
    ("Export…", "", "export"),
    ("Print…", "Ctrl+P", "print"),
    ("Update in Foundry VTT", "Ctrl+Shift+U", "vtt-update"),
    ("VTT connections…", "relay and API key", "vtt-connections"),
    ("Pack builder…", "own asset packs", "pack-builder"),
    ("Installed mods…", "own tools and formats", "mods"),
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
    ("Add a level above", "the current one", "add-level"),
    ("Add a level below", "the current one", "add-level-below"),
    ("Library: assets", "", "library-assets"),
    ("Library: stamps", "", "library-stamps"),
];

impl Session {
    /// Every command (tools, then what the menus do), with the view
    /// switches' states.
    pub fn commands(&self, switches: &ViewSwitches) -> Vec<Command> {
        let mut out = Vec::new();
        for t in self.tools() {
            let key = t
                .shortcut
                .map(|k| k.to_uppercase().to_string())
                .unwrap_or_default();
            out.push(Command::new(
                format!("tool:{}", t.id),
                format!("{} tool", t.name),
                key,
            ));
        }
        let editor = self.document.editor();
        let selected = !self.selection.is_empty() || self.selection.element().is_some();
        for (label, key, name) in WINDOW {
            let mut command = Command::new(name, label, key);
            command.enabled = match name {
                "undo" => editor.undo_label().is_some(),
                "redo" => editor.redo_label().is_some(),
                "copy" | "cut" => !self.selection.is_empty(),
                "paste" => self.clipboard.is_some(),
                "delete" => selected,
                _ => true,
            };
            out.push(command);
        }
        for (i, name) in self.vtt_targets().into_iter().enumerate().skip(1) {
            out.push(Command::new(
                format!("send:{i}"),
                format!("Send to {name}…"),
                "",
            ));
        }
        let on = |b: bool| if b { "on" } else { "off" };
        let s = switches;
        for (label, state, name) in [
            ("Light preview", s.light_preview, "light-preview"),
            ("Levels below", s.levels_below, "levels-below"),
            ("Vision preview", s.vision_preview, "vision-preview"),
            ("Editor marks", s.editor_marks, "editor-marks"),
            ("Legend", s.legend, "legend"),
            ("Wall check", s.wall_check, "wall-check"),
            ("Snap to objects", s.snap_objects, "snap-objects"),
        ] {
            out.push(Command::new(
                name,
                label,
                format!("{} – switch {}", on(state), on(!state)),
            ));
        }
        let layer = self.target_layer().map(|l| l.name).unwrap_or_default();
        for (label, detail, pick) in [
            ("Select objects on this layer", layer, "layer"),
            (
                "Select the same asset",
                "every object like the selected".to_string(),
                "same-asset",
            ),
            ("Invert the selection", "objects".to_string(), "invert"),
            ("Select nothing", String::new(), "nothing"),
        ] {
            out.push(Command::new(format!("select:{pick}"), label, detail));
        }
        let (unsaved, open) = self.collection_state();
        for (what, label, detail, enabled) in [
            ("new", "New collection…", "maps in categories", true),
            ("open", "Open collection…", "", true),
            ("close", "Close the collection", "", open),
            ("add-open", "Add this map to the collection", "", open),
            ("add-maps", "Add maps to the collection…", "", open),
            (
                "pack",
                "Share the collection as one file…",
                "with its maps, also as a backup",
                open,
            ),
            (
                "package",
                "Export all maps…",
                "the collection as one Foundry module",
                open,
            ),
            ("save-all", "Save all maps", "", unsaved),
        ] {
            let mut command = Command::new(format!("collection:{what}"), label, detail);
            command.enabled = enabled;
            out.push(command);
        }
        for (id, label, detail, enabled) in [
            (
                "import:packs",
                "Import packs…",
                "asset packs",
                !self.importing(),
            ),
            (
                "import:folder",
                "Import images…",
                "a folder of images",
                !self.importing(),
            ),
            ("install-mods", "Install mods…", "", true),
            (
                "remove-terrain",
                "Remove this level's terrain…",
                "",
                self.document.scene().terrain.is_some(),
            ),
        ] {
            let mut command = Command::new(id, label, detail);
            command.enabled = enabled;
            out.push(command);
        }
        for (id, title) in self.mod_commands() {
            out.push(Command {
                group: CommandGroup::Mods,
                ..Command::new(id, title, "")
            });
        }
        out.push(Command::new(
            "fix-walls",
            "Fix overlapping walls",
            "every level",
        ));
        let scene = self.document.scene();
        for (i, (kind, g)) in GRIDS.iter().enumerate() {
            let current = if *kind == scene.grid.kind {
                "current"
            } else {
                ""
            };
            out.push(Command::new(
                format!("grid:{i}"),
                format!("Grid: {g}"),
                current,
            ));
        }
        let darkness = darkness_index(scene.darkness);
        for (i, d) in DARKNESS_NAMES.iter().enumerate() {
            let current = if i == darkness { "current" } else { "" };
            out.push(Command::new(
                format!("darkness:{i}"),
                format!("Darkness: {d}"),
                current,
            ));
        }
        for (i, l) in scene.levels().iter().enumerate() {
            let current = if l.id == scene.level.id {
                "current"
            } else {
                ""
            };
            out.push(Command::new(
                format!("level:{i}"),
                format!("Level: {}", l.name),
                current,
            ));
        }
        out
    }

    /// The palette's rows.
    pub fn palette_rows(&self) -> Vec<PaletteRow> {
        let shown = &self.palette.shown;
        shown
            .iter()
            .enumerate()
            .map(|(i, c)| PaletteRow {
                head: i == 0 || shown[i - 1].group != c.group,
                group: c.group.label().into(),
                label: c.label.clone(),
                detail: c.detail.clone(),
            })
            .collect()
    }

    /// Counts up whenever the palette's rows change.
    pub fn palette_revision(&self) -> u64 {
        self.palette.revision
    }

    /// The palette opened: gathers what it searches, the window's own
    /// `choices` too.
    pub(crate) fn palette_opened(&mut self, switches: &ViewSwitches, choices: Vec<WindowChoice>) {
        self.palette.commands = self.commands(switches);
        self.palette.commands.extend(choices.into_iter().map(|c| {
            let current = if c.current { "current" } else { "" };
            Command::new(c.id, c.label, current)
        }));
        self.palette.stamps = self
            .stamp_names()
            .into_iter()
            .map(|(key, name)| Command {
                group: CommandGroup::Stamps,
                ..Command::new(format!("stamp:{key}"), name, "stamp it")
            })
            .collect();
        self.palette_search("");
    }

    /// Finds `query` in the commands and stamps at once; assets follow
    /// from a background lookup.
    pub(crate) fn palette_search(&mut self, query: &str) {
        let p = &mut self.palette;
        p.generation += 1;
        p.revision += 1;
        let (mods, commands): (Vec<_>, Vec<_>) = p
            .commands
            .iter()
            .cloned()
            .partition(|c| c.group == CommandGroup::Mods);
        let mut shown: Vec<Command> = rank(&commands, query, PER_GROUP)
            .into_iter()
            .chain(rank(&mods, query, PER_GROUP))
            .cloned()
            .collect();
        let query = query.trim().to_string();
        if !query.is_empty() {
            shown.extend(rank(&p.stamps, &query, PER_GROUP / 2).into_iter().cloned());
        }
        p.shown = shown;
        if query.chars().count() < 2 {
            return;
        }
        let generation = p.generation;
        let open_library = Arc::clone(&self.ports.open_library);
        self.spawn(move |report| {
            let found = open_library()
                .ok()
                .and_then(|l| {
                    l.search(&AssetQuery {
                        text: query,
                        limit: ASSETS,
                        ..AssetQuery::default()
                    })
                    .ok()
                })
                .unwrap_or_default();
            let assets: Vec<Command> = found
                .into_iter()
                .map(|a| Command {
                    group: CommandGroup::Assets,
                    ..Command::new(format!("asset:{}", a.hash.as_str()), a.name, a.pack)
                })
                .collect();
            report.send(move |session| session.palette_assets(generation, assets));
        });
    }

    /// Adds the assets found, if they are for the newest search.
    fn palette_assets(&mut self, generation: u64, assets: Vec<Command>) {
        let p = &mut self.palette;
        if generation != p.generation || assets.is_empty() {
            return;
        }
        p.shown.retain(|c| c.group != CommandGroup::Assets);
        p.shown.extend(assets);
        p.revision += 1;
    }

    /// Runs the palette's row `index`.
    pub(crate) fn run_palette_row(&mut self, index: usize, cx: &mut Context) {
        if let Some(id) = self.palette.shown.get(index).map(|c| c.id.clone()) {
            self.run_command(&id, cx);
        }
    }

    /// Runs command `id`: the session does what it can, the window the
    /// rest ([`Event::WindowCommand`]).
    pub(crate) fn run_command(&mut self, id: &str, cx: &mut Context) {
        let (kind, arg) = id.split_once(':').unwrap_or((id, ""));
        let index = || arg.parse::<usize>().ok();
        match kind {
            "tool" => {
                self.select_tool(arg, cx);
            }
            "level" => {
                if let Some(i) = index() {
                    self.switch_level(i);
                }
            }
            "grid" => {
                if let Some(&(kind, _)) = index().and_then(|i| GRIDS.get(i)) {
                    self.set_grid_kind(kind);
                }
            }
            "darkness" => {
                if let Some(&d) = index().and_then(|i| DARKNESS.get(i)) {
                    self.set_darkness(d);
                }
            }
            "send" => {
                if let Some(i) = index() {
                    self.events.push_back(Event::OpenSendDialog(i));
                }
            }
            "stamp" => {
                self.prefab_picked(arg, cx);
            }
            "asset" => {
                if let Some(hash) = ContentHash::parse(arg) {
                    self.pick_asset(hash, cx);
                }
            }
            "select" => self.select_pick(arg),
            "collection" => match arg {
                "new" => self.new_collection(),
                "open" => self.open_collection(),
                "close" => self.close_collection(),
                "add-open" => self.add_open_map_to_collection(cx),
                "pack" => self.pack_collection(),
                "add-maps" => self.add_maps_to_collection(),
                "package" => self
                    .events
                    .push_back(Event::WindowCommand("package".into())),
                _ => self.save_all_maps(),
            },
            "mod" => self.run_mod_command(id, cx),
            "fix-walls" => self.fix_walls(cx),
            "import" if arg == "packs" => self.import_packs(),
            "import" => self.import_folder(),
            "install-mods" => self.install_mod(),
            "remove-terrain" => self.remove_terrain(),
            _ => self.events.push_back(Event::WindowCommand(id.to_string())),
        }
    }

    /// Changes which objects are selected (palette actions without a
    /// button).
    fn select_pick(&mut self, pick: &str) {
        let scene = self.document.scene();
        let ids = match pick {
            "layer" => self
                .document
                .object_layer()
                .map(|l| selection::on_layer(scene, l))
                .unwrap_or_default(),
            "same-asset" => selection::same_assets(scene, &self.selection),
            "invert" => selection::inverted(scene, &self.selection),
            _ => Vec::new(),
        };
        if pick == "same-asset" && self.selection.ids().is_empty() {
            self.set_status("Select an object first; this selects every one like it".into());
            return;
        }
        if pick != "invert" {
            self.selection.clear_element();
        }
        self.selection.set(ids);
        self.set_status(self.selection_status());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(label: &str) -> Command {
        Command::new("x", label, "")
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
            command("Fix overlapping walls"),
            command("Wall check"),
            command("Wall tool"),
            command("Darkness: Night"),
        ];
        let labels: Vec<&str> = rank(&all, "wall", 10)
            .iter()
            .map(|c| c.label.as_str())
            .collect();
        assert_eq!(labels, ["Wall check", "Wall tool", "Fix overlapping walls"]);
        assert_eq!(rank(&all, "", 2).len(), 2, "at most the limit");
        assert!(rank(&all, "stairs", 10).is_empty());
    }
}
