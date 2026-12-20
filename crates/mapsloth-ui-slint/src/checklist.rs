//! "Ready for the VTT?" (UI5, ADR-0059): the menu bar's checklist of what
//! an export needs on every level (`application::vtt_check`), with Fix
//! and Show. Checked again a moment after the map changes, and when the
//! list opens.

use std::time::Duration;

use mapsloth_application::{
    camera::Camera,
    levels,
    vtt_check::{self, OnLevel, Readiness},
    wall_check,
};
use mapsloth_domain::{geometry::Point, id::LevelId};
use slint::{ComponentHandle, ModelRc, Timer, TimerMode, VecModel};

use crate::{MainWindow, Shared, State, action, generated::CheckRow, with_state};

/// How often the checklist looks whether the map changed.
const INTERVAL: Duration = Duration::from_millis(1500);

/// Row states, as `CheckRow.state` shows them.
const OK: i32 = 0;
const WARN: i32 = 1;
const NOTE: i32 = 2;

/// The last check and which finding each Show went to.
#[derive(Default)]
pub struct Checklist {
    /// The (document, revision) it was made for.
    made_for: Option<(u64, u64)>,
    report: Readiness,
    /// The next overlap, door or portal Show goes to.
    next: [usize; 3],
}

fn row(state: i32, title: String, detail: String, action: &str) -> CheckRow {
    CheckRow {
        state,
        title: title.into(),
        detail: detail.into(),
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
            OK,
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
            WARN,
            format!("Walls: {}", count(r.overlaps.len(), "overlap", "overlaps")),
            detail,
            action,
        ));
    }
    if r.narrow_doors.is_empty() {
        out.push(row(
            OK,
            "Doors fit a medium token".into(),
            String::new(),
            "",
        ));
    } else {
        out.push(row(
            WARN,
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
            WARN,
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
        out.push(row(OK, "Stairs linked".into(), pairs.join(", "), ""));
    } else if levels > 1 {
        out.push(row(
            NOTE,
            "No stairs between levels".into(),
            "Tokens can't change levels in the VTT (Portal tool)".into(),
            "",
        ));
    }
    let darkness = darkness_name(r.darkness);
    if r.lights_in_daylight() {
        out.push(row(
            WARN,
            format!(
                "{}, darkness {darkness}",
                count(r.lights, "Light", "Lights")
            ),
            "VTTs show lights only where it's dark: Map › Darkness".into(),
            "",
        ));
    } else if r.lights > 0 {
        out.push(row(
            OK,
            format!(
                "{}, darkness {darkness}",
                count(r.lights, "Light", "Lights")
            ),
            "They show in the VTT".into(),
            "",
        ));
    } else if r.darkness > 0.0 {
        out.push(row(
            NOTE,
            format!("No lights, darkness {darkness}"),
            "Tokens see only by their own light".into(),
            "",
        ));
    }
    if r.missing.is_empty() {
        out.push(row(
            OK,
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
            WARN,
            format!("Assets: {} missing", r.missing.len()),
            "Left out of the exported images: import their packs".into(),
            "",
        ));
    }
    out
}

/// Checks again if the map changed since the last check (or `force`).
fn update(ui: &MainWindow, s: &mut State, force: bool) {
    let made_for = (
        s.session.document().generation(),
        s.session.document().editor().revision(),
    );
    if !force && s.checklist.made_for == Some(made_for) {
        return;
    }
    let report = {
        let library = s.assets.library.borrow();
        vtt_check::check(s.session.document().scene(), &|h| {
            library.asset(h).ok().flatten().is_some()
        })
    };
    let levels = s.session.document().scene().levels().len();
    ui.set_check_rows(ModelRc::new(VecModel::from(rows(&report, levels))));
    ui.set_check_issues(i32::try_from(report.issues()).unwrap_or(i32::MAX));
    s.checklist = Checklist {
        made_for: Some(made_for),
        report,
        next: s.checklist.next,
    };
}

/// Switches to `found`'s level and centers the view on it.
fn show(s: &mut State, found: (&str, LevelId, Point)) {
    let (what, level, at) = found;
    if s.session.document().scene().level.id != level {
        *s.session.selection_mut() = Default::default();
        if let Err(e) = levels::switch_level(s.session.document_mut().editor_mut(), level) {
            s.status = format!("Could not switch the level: {e}");
            return;
        }
    }
    let zoom = s.session.camera().map_or(48.0, |c| c.zoom.max(48.0));
    *s.session.camera_mut() = Some(Camera { center: at, zoom });
    s.status = format!("{what} on {}", s.session.document().scene().level.name);
}

/// The next finding of kind `k` (0 walls, 1 doors, 2 portals) Show goes to.
fn next_finding(s: &mut State, k: usize) -> Option<(&'static str, LevelId, Point)> {
    let r = &s.checklist.report;
    let all: Vec<(LevelId, Point)> = match k {
        0 => r.overlaps.iter().map(|f| (f.level.id, f.at)).collect(),
        1 => r.narrow_doors.iter().map(|f| (f.level.id, f.at)).collect(),
        _ => r.unlinked.iter().map(|f| (f.level.id, f.at)).collect(),
    };
    if all.is_empty() {
        return None;
    }
    let i = s.checklist.next[k] % all.len();
    s.checklist.next[k] = i + 1;
    let what = [
        "Overlapping walls",
        "A narrow door",
        "A portal leading nowhere",
    ][k];
    Some((what, all[i].0, all[i].1))
}

/// The row's action: Fix the walls, or Show the next finding.
fn act(s: &mut State, index: usize) {
    // Rows are built in a fixed order: walls, doors, then portals (if any).
    let kinds = {
        let r = &s.checklist.report;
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
        && s.checklist
            .report
            .overlaps
            .iter()
            .any(|o| !o.item.ambiguous);
    if fixable {
        let State {
            session, services, ..
        } = s;
        s.status = match wall_check::fix_overlaps_on_every_level(
            session.document_mut().editor_mut(),
            services.ids.as_mut(),
        ) {
            Ok(n) => format!("Fixed {} on every level", count(n, "overlap", "overlaps")),
            Err(e) => format!("Could not fix the walls: {e}"),
        };
        return;
    }
    if let Some(found) = next_finding(s, kind) {
        show(s, found);
    }
}

/// Connects the checklist; keep the returned timer alive.
pub fn connect(ui: &MainWindow, state: &Shared) -> Timer {
    ui.on_check_opened(action(ui, state, |ui, s| update(ui, s, true)));
    ui.on_check_action(with_state(ui, state, |ui, s, index: i32| {
        act(s, usize::try_from(index).unwrap_or(usize::MAX));
        update(ui, s, true);
    }));
    let (weak, state) = (ui.as_weak(), state.clone());
    let timer = Timer::default();
    timer.start(TimerMode::Repeated, INTERVAL, move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        // Skipped while a callback holds the state; the next tick checks.
        if let Ok(mut s) = state.try_borrow_mut() {
            update(&ui, &mut s, false);
        }
    });
    timer
}
