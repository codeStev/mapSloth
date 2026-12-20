//! Walls in the Select tool and Wall check: select a wall, drag its
//! points, mark and fix overlaps (the Wall tool is in `mapsloth-tools`).

use mapsloth_session::Intent;
use mapsloth_session::domain::geometry::Point;
use mapsloth_session::plugin_api::ToolKey;
use slint::{ModelRc, SharedString, VecModel};

use crate::{
    MainWindow, Shared, State, action, door, fill, generated::IssueBadge, hosted, intents::send,
    light, path,
};

/// Dots of `radius` logical pixels at `points` (path commands).
fn dots(s: &State, points: &[Point], radius: f64) -> String {
    let Some(camera) = s.session.camera() else {
        return String::new();
    };
    points
        .iter()
        .map(|p| {
            let q = camera.world_to_screen(*p, s.map_size);
            let r = radius;
            format!(
                "M {:.1} {:.1} A {r} {r} 0 1 0 {:.1} {:.1} A {r} {r} 0 1 0 {:.1} {:.1} Z ",
                q.x - r,
                q.y,
                q.x + r,
                q.y,
                q.x - r,
                q.y
            )
        })
        .collect()
}

/// Pushes the outlines of what is being drawn and what is selected: the
/// draft's points as dots and a line on to the cursor, so the first click
/// already shows.
pub fn show_outlines(ui: &MainWindow, s: &State) {
    // The selected door's ends are handles for resizing.
    let handles = door::selected_ends(s).map_or_else(Vec::new, |(_, ends)| ends.to_vec());
    ui.set_draft_dots(dots(s, &handles, 4.0).into());
    let scene = s.session.document().scene();
    let highlight = if let Some(p) = path::highlight(s) {
        p
    } else if let Some(light) = light::highlight(s) {
        light
    } else if let Some(door) = door::highlight(s) {
        door
    } else if let Some(wall) = s.session.selection().wall().and_then(|id| scene.wall(id)) {
        fill::path(s, &wall.points, false)
    } else if let Some(f) = s.session.selection().fill().and_then(|id| scene.fill(id)) {
        fill::path(s, &f.polygon, true)
    } else {
        String::new()
    };
    ui.set_highlight_path(highlight.into());
}

/// Marks overlapping walls red and narrow doors orange and sums them up
/// (while Wall check is on), as the session finds them.
pub fn show_overlaps(ui: &MainWindow, s: &State) {
    if !ui.get_wall_check() {
        ui.set_overlap_path(SharedString::new());
        ui.set_narrow_path(SharedString::new());
        ui.set_overlap_count(0);
        ui.set_wall_issues(false);
        return;
    }
    let issues = s.session.wall_issues();
    let path: String = issues
        .overlaps
        .iter()
        .map(|(a, b)| fill::path(s, &[*a, *b], false))
        .collect();
    let narrow_path: String = issues
        .narrow
        .iter()
        .map(|d| fill::path(s, &[d.from, d.to], false))
        .collect();
    ui.set_overlap_path(path.into());
    ui.set_narrow_path(narrow_path.into());
    ui.set_overlap_count(i32::try_from(issues.overlaps.len()).unwrap_or(i32::MAX));
    ui.set_wall_issues(!issues.overlaps.is_empty() || !issues.narrow.is_empty());
    ui.set_overlap_summary(issues.summary.into());
    // Badges with the width at narrow doors; the one "Next" showed is lit.
    let badges: Vec<IssueBadge> = s
        .session
        .camera()
        .map(|camera| {
            issues
                .narrow
                .iter()
                .map(|d| {
                    let q = camera.world_to_screen(d.mid, s.map_size);
                    IssueBadge {
                        x: q.x as f32,
                        y: q.y as f32,
                        label: d.label.as_str().into(),
                        current: issues.current == Some(d.mid),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    ui.set_issue_badges(ModelRc::new(VecModel::from(badges)));
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    ui.on_next_wall_issue(action(ui, state, |ui, s| {
        send(ui, s, Intent::NextWallIssue);
    }));
    ui.on_fix_overlaps(action(ui, state, |ui, s| {
        send(ui, s, Intent::FixOverlaps);
    }));
    ui.on_confirm(action(ui, state, |ui, s| {
        hosted::key(ui, s, ToolKey::Enter);
    }));
}
