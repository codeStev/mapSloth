//! "Ready for the VTT?" (ADR-0059): the checklist of what an export needs
//! on every level (`application::vtt_check`), with Fix and Show. Checked
//! again when the map changed, and when the list opens.

use mapsloth_application::{
    camera::Camera,
    levels,
    ports::AssetLibrary,
    vtt_check::{self, OnLevel, Readiness},
    wall_check,
};
use mapsloth_domain::{geometry::Point, id::LevelId};

use crate::{Context, Session};

/// How a checklist row stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum CheckState {
    /// Fine.
    Ok,
    /// Needs a look.
    Warn,
    /// Worth knowing.
    Note,
}

/// A row of the checklist.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct CheckRow {
    /// How it stands.
    pub state: CheckState,
    /// What it is about.
    pub title: String,
    /// More about it.
    pub detail: String,
    /// "Fix", "Show" or "" (none).
    pub action: String,
}

/// The last check and which finding each Show went to.
#[derive(Default)]
pub(crate) struct Checklist {
    /// The (document, revision) it was made for.
    made_for: Option<(u64, u64)>,
    report: Readiness,
    rows: Vec<CheckRow>,
    /// The next overlap, door or portal Show goes to.
    next: [usize; 3],
}

fn row(state: CheckState, title: String, detail: String, action: &str) -> CheckRow {
    CheckRow {
        state,
        title,
        detail,
        action: action.into(),
    }
}

/// `n thing`/`n things`.
fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The levels findings are on, in order, each once.
fn level_names<T>(found: &[OnLevel<T>]) -> String {
    let mut names: Vec<&str> = Vec::new();
    for f in found {
        if !names.contains(&f.level.name.as_str()) {
            names.push(&f.level.name);
        }
    }
    names.join(", ")
}

fn darkness_name(darkness: f64) -> &'static str {
    match darkness {
        d if d <= 0.0 => "Daylight",
        d if d < 0.55 => "Dusk",
        d if d < 0.85 => "Night",
        _ => "Pitch dark",
    }
}

/// The checklist's rows for `r` on a map with `levels` levels.
fn rows(r: &Readiness, levels: usize) -> Vec<CheckRow> {
    let mut out = Vec::new();
    // Walls on walls: fixable unless both have doors there.
    if r.overlaps.is_empty() {
        out.push(row(
            CheckState::Ok,
            "Walls: no overlaps".into(),
            "Doors open where they should".into(),
            "",
        ));
    } else {
        let by_hand = r.overlaps.iter().filter(|o| o.item.ambiguous).count();
        let mut detail = level_names(&r.overlaps);
        if by_hand > 0 {
            detail.push_str(&format!(" · {by_hand} with doors on both walls: by hand"));
        }
        let action = if by_hand < r.overlaps.len() {
            "Fix"
        } else {
            "Show"
        };
        out.push(row(
            CheckState::Warn,
            format!("Walls: {}", count(r.overlaps.len(), "overlap", "overlaps")),
            detail,
            action,
        ));
    }
    if r.narrow_doors.is_empty() {
        out.push(row(
            CheckState::Ok,
            "Doors fit a medium token".into(),
            String::new(),
            "",
        ));
    } else {
        out.push(row(
            CheckState::Warn,
            format!("Doors: {} narrower than a cell", r.narrow_doors.len()),
            format!(
                "{} · a medium token won't fit",
                level_names(&r.narrow_doors)
            ),
            "Show",
        ));
    }
    if !r.unlinked.is_empty() {
        out.push(row(
            CheckState::Warn,
            format!("Portals: {} lead nowhere", r.unlinked.len()),
            format!(
                "{} · link them in the Portal tool",
                level_names(&r.unlinked)
            ),
            "Show",
        ));
    }
    if !r.stairs.is_empty() {
        let mut pairs: Vec<String> = Vec::new();
        for (a, b) in &r.stairs {
            let pair = format!("{a} ↔ {b}");
            let back = format!("{b} ↔ {a}");
            if !pairs.contains(&pair) && !pairs.contains(&back) {
                pairs.push(pair);
            }
        }
        out.push(row(
            CheckState::Ok,
            "Stairs linked".into(),
            pairs.join(", "),
            "",
        ));
    } else if levels > 1 {
        out.push(row(
            CheckState::Note,
            "No stairs between levels".into(),
            "Tokens can't change levels in the VTT (Portal tool)".into(),
            "",
        ));
    }
    let darkness = darkness_name(r.darkness);
    if r.lights_in_daylight() {
        out.push(row(
            CheckState::Warn,
            format!(
                "{}, darkness {darkness}",
                count(r.lights, "Light", "Lights")
            ),
            "VTTs show lights only where it's dark: set the map's Darkness".into(),
            "",
        ));
    } else if r.lights > 0 {
        out.push(row(
            CheckState::Ok,
            format!(
                "{}, darkness {darkness}",
                count(r.lights, "Light", "Lights")
            ),
            "They show in the VTT".into(),
            "",
        ));
    } else if r.darkness > 0.0 {
        out.push(row(
            CheckState::Note,
            format!("No lights, darkness {darkness}"),
            "Tokens see only by their own light".into(),
            "",
        ));
    }
    if r.missing.is_empty() {
        out.push(row(
            CheckState::Ok,
            "No missing assets".into(),
            if r.assets == 0 {
                "The map uses no assets yet".into()
            } else {
                format!(
                    "All {} the map uses are in the library",
                    count(r.assets, "asset", "assets")
                )
            },
            "",
        ));
    } else {
        out.push(row(
            CheckState::Warn,
            format!("Assets: {} missing", r.missing.len()),
            "Left out of the exported images: import their packs".into(),
            "",
        ));
    }
    out
}

impl Session {
    /// The checklist's rows (as checked last).
    pub fn checklist(&self) -> &[CheckRow] {
        &self.checklist.rows
    }

    /// How many things need a look before exporting.
    pub fn checklist_issues(&self) -> usize {
        self.checklist.report.issues()
    }

    /// Checks again if the map changed since the last check (or `force`).
    pub(crate) fn check(&mut self, force: bool, library: &dyn AssetLibrary) {
        let made_for = (
            self.document.generation(),
            self.document.editor().revision(),
        );
        if !force && self.checklist.made_for == Some(made_for) {
            return;
        }
        let report = vtt_check::check(self.document.scene(), &|h| {
            library.asset(h).ok().flatten().is_some()
        });
        let levels = self.document.scene().levels().len();
        self.checklist = Checklist {
            made_for: Some(made_for),
            rows: rows(&report, levels),
            report,
            next: self.checklist.next,
        };
    }

    /// Switches to `found`'s level and centres the view on it.
    fn show_finding(&mut self, found: (&str, LevelId, Point)) {
        let (what, level, at) = found;
        if self.document.scene().level.id != level {
            self.selection = Default::default();
            if let Err(e) = levels::switch_level(self.document.editor_mut(), level) {
                self.set_status(format!("Could not switch the level: {e}"));
                return;
            }
        }
        let zoom = self.camera.map_or(48.0, |c| c.zoom.max(48.0));
        self.camera = Some(Camera { center: at, zoom });
        let status = format!("{what} on {}", self.document.scene().level.name);
        self.set_status(status);
    }

    /// The next finding of kind `k` (0 walls, 1 doors, 2 portals) Show
    /// goes to.
    fn next_finding(&mut self, k: usize) -> Option<(&'static str, LevelId, Point)> {
        let r = &self.checklist.report;
        let all: Vec<(LevelId, Point)> = match k {
            0 => r.overlaps.iter().map(|f| (f.level.id, f.at)).collect(),
            1 => r.narrow_doors.iter().map(|f| (f.level.id, f.at)).collect(),
            _ => r.unlinked.iter().map(|f| (f.level.id, f.at)).collect(),
        };
        if all.is_empty() {
            return None;
        }
        let i = self.checklist.next[k] % all.len();
        self.checklist.next[k] = i + 1;
        let what = [
            "Overlapping walls",
            "A narrow door",
            "A portal leading nowhere",
        ][k];
        Some((what, all[i].0, all[i].1))
    }

    /// Row `index`'s action: Fix the walls, or Show the next finding.
    pub(crate) fn check_action(&mut self, index: usize, cx: &mut Context) {
        // Rows are built in a fixed order: walls, doors, then portals (if any).
        let kinds = {
            let r = &self.checklist.report;
            let mut k = vec![0, 1];
            if !r.unlinked.is_empty() {
                k.push(2);
            }
            k
        };
        let Some(&kind) = kinds.get(index) else {
            return;
        };
        let fixable = kind == 0
            && self
                .checklist
                .report
                .overlaps
                .iter()
                .any(|o| !o.item.ambiguous);
        if fixable {
            self.fix_walls(cx);
        } else if let Some(found) = self.next_finding(kind) {
            self.show_finding(found);
        }
        self.check(true, cx.library);
    }

    /// Removes redundant overlapping walls on every level.
    pub(crate) fn fix_walls(&mut self, cx: &mut Context) {
        let status =
            match wall_check::fix_overlaps_on_every_level(self.document.editor_mut(), cx.ids) {
                Ok(0) => "No overlapping walls to fix".into(),
                Ok(n) => format!("Fixed {} on every level", count(n, "overlap", "overlaps")),
                Err(e) => format!("Could not fix the walls: {e}"),
            };
        self.set_status(status);
    }
}
