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
//! answer save
//! press save
//! expect status starts "Saved"
//! ```
//!
//! - `press <id>`: an action element.
//! - `answer save`: the next question where to save a map takes the
//!   suggested name (in the runner's folder). Answers are given before the
//!   step that asks; a runner fails on a question nobody answered, and on
//!   an answer left over at the end.
//! - `expect <id> "<text>"`, `expect <id> starts "<text>"`: what a text
//!   element shows.

use std::{fs, path::Path};

use crate::{Answer, Event, PathRequest};

/// What a scenario step can do with an element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Pressed (a button, a menu entry, a tap).
    Action,
    /// Read (a text the UI shows).
    Text,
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
        id: "title",
        kind: Kind::Text,
        about: "The open map's title: its file name, or Untitled map.",
    },
    Element {
        id: "status",
        kind: Kind::Text,
        about: "The status line: what was done last.",
    },
];

/// How a question gets answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    /// Where to save a map: the suggested name, in the runner's folder.
    SaveAsSuggested,
}

/// How an expected text is compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Match {
    /// The whole text.
    Is,
    /// Its start.
    StartsWith,
}

/// One step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Press an action element.
    Press(&'static str),
    /// Answer the next question so.
    Answer(Reply),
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
        }
    }
}

/// A scenario: its name (the file's) and its steps.
#[derive(Debug, Clone, PartialEq, Eq)]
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
            "answer" => match rest {
                "save" => Step::Answer(Reply::SaveAsSuggested),
                _ => return Err(format!("line {n}: can't answer `{rest}`")),
            },
            "expect" => {
                let (id, rest) = rest.split_once(' ').unwrap_or((rest, ""));
                let id = element(id, Kind::Text, n)?;
                let rest = rest.trim();
                let (how, text) = match rest.strip_prefix("starts ") {
                    Some(text) => (Match::StartsWith, text.trim()),
                    None => (Match::Is, rest),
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

/// The answer `reply` gives to `question`, with files in `folder`; `None`
/// when it doesn't answer that question.
pub fn answer(reply: Reply, question: &Event, folder: &Path) -> Option<Answer> {
    match (reply, question) {
        (Reply::SaveAsSuggested, Event::AskPath(PathRequest::Save { suggested, .. })) => {
            Some(Answer::Path(Some(folder.join(suggested))))
        }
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
            "# comment\npress new-map\n\nanswer save\npress save\nexpect title \"Untitled map\"\nexpect status starts \"Saved\"\n",
        )
        .unwrap();
        assert_eq!(
            s.steps,
            [
                Step::Press("new-map"),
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
        assert_eq!(err("click save"), "line 1: unknown step `click`");
    }

    #[test]
    fn the_repository_s_scenarios_are_valid() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
        assert!(!all(&dir).unwrap().is_empty());
    }
}
