//! Scenario tests (ADR-0099, ADR-0108): written once in `scenarios/` at
//! the repository's root and run on the session, the desktop window and
//! the Compose app. Steps address the elements below by their semantic id;
//! each runner turns a step into what its UI does (a tap, a menu entry and
//! its dialog, an intent).
//!
//! ```text
//! # Saving a new map names it after its file.
//! press new-map
//! expect title "Untitled map"
//! tool mapsloth.wall
//! tap 2,2 8,2 8,2
//! answer save
//! press save
//! expect status starts "Saved"
//! ```
//!
//! - `press <id>`: an action element.
//! - `tool <tool id>`: switches to a tool (one of the session's tools).
//! - `tap <x>,<y> …`: taps the map at grid points (a press and a release
//!   each, without modifiers), in order.
//! - `panel <widget id>`: presses a button in the active tool's panel.
//! - `wheel <command id>`: taps the open tool wheel's entry that runs the
//!   command (`undo`, `tool:mapsloth.wall`).
//! - `answer save`: the next question where to save a map or an export takes the
//!   suggested name (in the runner's folder); `answer packs`: the next
//!   question which packs to import takes the packs in the runner's folder
//!   (the runners copy `scenarios/packs` there). Answers are given before the
//!   step that asks; a runner fails on a question nobody answered, and on
//!   an answer left over at the end.
//! - `expect <id> "<text>"`, `expect <id> starts "<text>"`,
//!   `expect <id> contains "<text>"`: what a text element shows (`contains`
//!   for texts worded per UI, ADR-0109), waited for up to [`WAIT`] (background jobs, e.g. an
//!   import, finish in their time).

use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use mapsloth_domain::geometry::Point;

use crate::{Answer, Event, FileFilter, PathRequest, ToolWheel};

/// How long an `expect` waits for its text (background jobs).
pub const WAIT: Duration = Duration::from_secs(10);

/// What a scenario step can do with an element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Pressed (a button, a menu entry, a tap).
    Action,
    /// Read (a text the UI shows).
    Text,
    /// The map, tapped at grid points.
    Map,
}

/// An element both UIs mark with its id: Compose with `testTag`, the
/// desktop in its scenario driver (`xtask parity` checks both).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Element {
    /// The semantic id.
    pub id: &'static str,
    /// Pressed or read.
    pub kind: Kind,
    /// What it is.
    pub about: &'static str,
}

/// Every element scenarios may address.
pub const ELEMENTS: &[Element] = &[
    Element {
        id: "new-map",
        kind: Kind::Action,
        about: "Starts a new, empty map.",
    },
    Element {
        id: "save",
        kind: Kind::Action,
        about: "Saves the map (asking where, the first time).",
    },
    Element {
        id: "new-collection",
        kind: Kind::Action,
        about: "Starts a new map collection (asking where).",
    },
    Element {
        id: "add-to-collection",
        kind: Kind::Action,
        about: "Adds the open map to the collection (asking where to save it, if it was never saved).",
    },
    Element {
        id: "save-all",
        kind: Kind::Action,
        about: "Saves every map with unsaved changes that has a file.",
    },
    Element {
        id: "export",
        kind: Kind::Action,
        about: "Exports the map in the first format (asking where).",
    },
    Element {
        id: "undo",
        kind: Kind::Action,
        about: "Takes the last edit back.",
    },
    Element {
        id: "redo",
        kind: Kind::Action,
        about: "Does the edit taken back again.",
    },
    Element {
        id: "delete",
        kind: Kind::Action,
        about: "Deletes the selection.",
    },
    Element {
        id: "duplicate",
        kind: Kind::Action,
        about: "Copies the selected objects and pastes the copy.",
    },
    Element {
        id: "turn",
        kind: Kind::Action,
        about: "Turns the selected objects by 90° clockwise.",
    },
    Element {
        id: "forward",
        kind: Kind::Action,
        about: "Moves the selected objects above the next one they overlap.",
    },
    Element {
        id: "back",
        kind: Kind::Action,
        about: "Moves the selected objects below the next one they overlap.",
    },
    Element {
        id: "done",
        kind: Kind::Action,
        about: "Finishes what the tool is drawing (Enter).",
    },
    Element {
        id: "undo-point",
        kind: Kind::Action,
        about: "Takes the last point of what is drawn back (Backspace).",
    },
    Element {
        id: "cancel",
        kind: Kind::Action,
        about: "Cancels what is drawn; again: leaves the tool (Esc).",
    },
    Element {
        id: "tool-wheel",
        kind: Kind::Action,
        about: "Opens the tool wheel in the middle of the map, or closes it.",
    },
    Element {
        id: "import-packs",
        kind: Kind::Action,
        about: "Imports asset packs into the library (asks which ones).",
    },
    Element {
        id: "install-mod",
        kind: Kind::Action,
        about: "Installs a mod (asks which one, then whether it may).",
    },
    Element {
        id: "next-wall-issue",
        kind: Kind::Action,
        about: "Shows Wall check's next finding (there only with findings).",
    },
    Element {
        id: "fix-overlaps",
        kind: Kind::Action,
        about: "Removes the current level's overlapping wall pieces (there only with some).",
    },
    Element {
        id: "add-level",
        kind: Kind::Action,
        about: "Adds a level above the current one and shows it.",
    },
    Element {
        id: "remove-level",
        kind: Kind::Action,
        about: "Removes the current level.",
    },
    Element {
        id: "add-layer",
        kind: Kind::Action,
        about: "Adds a layer above the one new objects go on.",
    },
    Element {
        id: "remove-layer",
        kind: Kind::Action,
        about: "Removes the layer new objects go on.",
    },
    Element {
        id: "map",
        kind: Kind::Map,
        about: "The map, where tools draw.",
    },
    Element {
        id: "title",
        kind: Kind::Text,
        about: "The open map's title: its file name, or Untitled map.",
    },
    Element {
        id: "level",
        kind: Kind::Text,
        about: "The name of the level shown.",
    },
    Element {
        id: "status",
        kind: Kind::Text,
        about: "The status line: what was done last.",
    },
    Element {
        id: "activity",
        kind: Kind::Text,
        about: "What runs in the background, else how the last of it went.",
    },
];

/// How a question gets answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    /// Where to save a map or an export: the suggested name, in the
    /// runner's folder.
    SaveAsSuggested,
    /// Which packs to import: those in the runner's folder.
    Packs,
    /// Which mod to install: the one in the runner's folder.
    Mod,
    /// Whether the mod may be installed, or removed: yes.
    Allow,
}

/// How an expected text is compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Match {
    /// The whole text.
    Is,
    /// Its start.
    StartsWith,
    /// A part of it (texts worded per UI, ADR-0109).
    Contains,
}

/// One step.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// Press an action element.
    Press(&'static str),
    /// Answer the next question so.
    Answer(Reply),
    /// Switch to the tool with this id.
    Tool(String),
    /// Tap the map at these grid points.
    Tap(Vec<Point>),
    /// Press the button with this id in the tool's panel.
    PanelButton(String),
    /// Tap the entry of the open tool wheel that runs this command.
    Wheel(String),
    /// A text element shows `text`.
    Expect {
        /// The text element.
        id: &'static str,
        /// Compared whole or by its start.
        how: Match,
        /// What it shows.
        text: String,
    },
}

impl Match {
    /// Whether `shown` is what's expected.
    pub fn fits(self, shown: &str, expected: &str) -> bool {
        match self {
            Match::Is => shown == expected,
            Match::StartsWith => shown.starts_with(expected),
            Match::Contains => shown.contains(expected),
        }
    }
}

/// A scenario: its name (the file's) and its steps.
#[derive(Debug, Clone, PartialEq)]
pub struct Scenario {
    /// The file name without `.scenario`.
    pub name: String,
    /// What happens, in order.
    pub steps: Vec<Step>,
}

fn element(id: &str, kind: Kind, line: usize) -> Result<&'static str, String> {
    match ELEMENTS.iter().find(|e| e.id == id) {
        Some(e) if e.kind == kind => Ok(e.id),
        Some(_) => Err(format!("line {line}: `{id}` can't be used so")),
        None => Err(format!("line {line}: no element `{id}`")),
    }
}

fn quoted(text: &str, line: usize) -> Result<String, String> {
    text.strip_prefix('"')
        .and_then(|t| t.strip_suffix('"'))
        .map(str::to_string)
        .ok_or_else(|| format!("line {line}: put the text in quotes"))
}

/// Grid points written `x,y x,y …`.
fn points(text: &str, line: usize) -> Result<Vec<Point>, String> {
    let bad = || format!("line {line}: points are written x,y (grid cells)");
    let points = text
        .split_whitespace()
        .map(|p| {
            let (x, y) = p.split_once(',').ok_or_else(bad)?;
            Ok(Point::new(
                x.parse().map_err(|_| bad())?,
                y.parse().map_err(|_| bad())?,
            ))
        })
        .collect::<Result<Vec<_>, String>>()?;
    if points.is_empty() {
        return Err(bad());
    }
    Ok(points)
}

/// Where the entry of the open tool wheel is that runs `command`, in the
/// map area.
pub fn wheel_entry(wheel: Option<ToolWheel>, command: &str) -> Result<Point, String> {
    let wheel = wheel.ok_or("the tool wheel isn't open")?;
    let entry = wheel.entries.iter().find(|e| e.command == command);
    entry.map(|e| e.at).ok_or_else(|| {
        let offered: Vec<&str> = wheel.entries.iter().map(|e| e.command.as_str()).collect();
        format!("the tool wheel has no `{command}`, only {offered:?}")
    })
}

/// Reads a scenario.
pub fn parse(name: &str, text: &str) -> Result<Scenario, String> {
    let mut steps = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let n = i + 1;
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (verb, rest) = line.split_once(' ').unwrap_or((line, ""));
        let rest = rest.trim();
        let step = match verb {
            "press" => Step::Press(element(rest, Kind::Action, n)?),
            "tool" if !rest.is_empty() => Step::Tool(rest.to_string()),
            "tap" => Step::Tap(points(rest, n)?),
            "panel" if !rest.is_empty() => Step::PanelButton(rest.to_string()),
            "wheel" if !rest.is_empty() => Step::Wheel(rest.to_string()),
            "answer" => match rest {
                "save" => Step::Answer(Reply::SaveAsSuggested),
                "packs" => Step::Answer(Reply::Packs),
                "mod" => Step::Answer(Reply::Mod),
                "allow" => Step::Answer(Reply::Allow),
                _ => return Err(format!("line {n}: can't answer `{rest}`")),
            },
            "expect" => {
                let (id, rest) = rest.split_once(' ').unwrap_or((rest, ""));
                let id = element(id, Kind::Text, n)?;
                let rest = rest.trim();
                let (how, text) = if let Some(text) = rest.strip_prefix("starts ") {
                    (Match::StartsWith, text.trim())
                } else if let Some(text) = rest.strip_prefix("contains ") {
                    (Match::Contains, text.trim())
                } else {
                    (Match::Is, rest)
                };
                Step::Expect {
                    id,
                    how,
                    text: quoted(text, n)?,
                }
            }
            _ => return Err(format!("line {n}: unknown step `{verb}`")),
        };
        steps.push(step);
    }
    Ok(Scenario {
        name: name.to_string(),
        steps,
    })
}

/// Every `*.scenario` in `dir`, by name.
pub fn all(dir: &Path) -> Result<Vec<Scenario>, String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_suffix(".scenario"))
        else {
            continue;
        };
        let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        out.push(parse(name, &text).map_err(|e| format!("{name}.scenario: {e}"))?);
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

/// The files in `folder` that `filter` lets through, by name.
fn files_of(folder: &Path, filter: &FileFilter) -> Vec<PathBuf> {
    let mut files: Vec<_> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| filter.extensions.iter().any(|x| x == e))
        })
        .collect();
    files.sort();
    files
}

/// The answer `reply` gives to `question`, with files in `folder`; `None`
/// when it doesn't answer that question.
pub fn answer(reply: Reply, question: &Event, folder: &Path) -> Option<Answer> {
    match (reply, question) {
        (Reply::SaveAsSuggested, Event::AskPath(PathRequest::Save { suggested, .. })) => {
            Some(Answer::Path(Some(folder.join(suggested))))
        }
        (Reply::SaveAsSuggested, Event::AskPath(PathRequest::Export { suggested, filters })) => {
            let extension = filters.first()?.extensions.first()?;
            Some(Answer::Path(Some(
                folder.join(format!("{suggested}.{extension}")),
            )))
        }
        (Reply::Packs, Event::AskPacks { filter } | Event::AskImages { filter }) => {
            Some(Answer::Paths(files_of(folder, filter)))
        }
        (Reply::Mod, Event::AskMods { filter }) => Some(Answer::Paths(files_of(folder, filter))),
        (Reply::Allow, Event::AskInstallMod { .. }) => Some(Answer::InstallMod(true)),
        (Reply::Allow, Event::AskRemoveMod { .. }) => Some(Answer::RemoveMod(true)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scenario_is_read_step_by_step() {
        let s = parse(
            "save",
            "# comment\npress new-map\ntool mapsloth.wall\ntap 2,2 8.5,2\n\nanswer save\npress save\nexpect title \"Untitled map\"\nexpect status starts \"Saved\"\n",
        )
        .unwrap();
        assert_eq!(
            s.steps,
            [
                Step::Press("new-map"),
                Step::Tool("mapsloth.wall".into()),
                Step::Tap(vec![Point::new(2.0, 2.0), Point::new(8.5, 2.0)]),
                Step::Answer(Reply::SaveAsSuggested),
                Step::Press("save"),
                Step::Expect {
                    id: "title",
                    how: Match::Is,
                    text: "Untitled map".into()
                },
                Step::Expect {
                    id: "status",
                    how: Match::StartsWith,
                    text: "Saved".into()
                },
            ]
        );
    }

    #[test]
    fn mistakes_say_which_line() {
        let err = |text| parse("x", text).unwrap_err();
        assert_eq!(err("press nothing"), "line 1: no element `nothing`");
        assert_eq!(err("\npress title"), "line 2: `title` can't be used so");
        assert_eq!(
            err("expect title Untitled"),
            "line 1: put the text in quotes"
        );
        assert_eq!(err("answer open"), "line 1: can't answer `open`");
        assert!(parse("x", "answer packs").is_ok());
        assert_eq!(
            parse("x", "expect status contains \"wall\"").unwrap().steps,
            [Step::Expect {
                id: "status",
                how: Match::Contains,
                text: "wall".into()
            }]
        );
        assert!(Match::Contains.fits("Tap wall points", "wall points"));
        assert_eq!(err("click save"), "line 1: unknown step `click`");
        assert_eq!(
            err("tap 2;3"),
            "line 1: points are written x,y (grid cells)"
        );
        assert_eq!(err("tap"), "line 1: points are written x,y (grid cells)");
        assert_eq!(err("tool"), "line 1: unknown step `tool`");
        assert_eq!(err("panel"), "line 1: unknown step `panel`");
    }

    #[test]
    fn packs_are_answered_with_the_folder_s_packs() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("b.dungeondraft_pack"), b"").unwrap();
        fs::write(dir.path().join("a.dungeondraft_pack"), b"").unwrap();
        fs::write(dir.path().join("map.slothmap"), b"").unwrap();
        let ask = Event::AskPacks {
            filter: crate::FileFilter {
                name: "Dungeondraft pack".into(),
                extensions: vec!["dungeondraft_pack".into()],
            },
        };
        let Some(Answer::Paths(paths)) = answer(Reply::Packs, &ask, dir.path()) else {
            panic!("packs are an answer");
        };
        let names: Vec<_> = paths
            .iter()
            .filter_map(|p| p.file_name()?.to_str())
            .collect();
        assert_eq!(names, ["a.dungeondraft_pack", "b.dungeondraft_pack"]);
        assert_eq!(answer(Reply::SaveAsSuggested, &ask, dir.path()), None);
    }

    #[test]
    fn the_repository_s_scenarios_are_valid() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
        assert!(!all(&dir).unwrap().is_empty());
    }
}
