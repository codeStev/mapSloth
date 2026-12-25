//! Walls in the Select tool and Wall check: select a wall, drag its
//! points, mark and fix overlaps (the Wall tool is in `mapsloth-tools`).

use mapsloth_session::Intent;
use mapsloth_session::plugin_api::ToolKey;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{
    MainWindow, Shared, State, action, fill,
    generated::{EditState, IssueBadge, MapState, StatusState, ViewState},
    hosted,
    intents::{look, send},
};

/// Pushes the outlines of what is selected, as the session marks them
/// (`Session::map_marks`, shared with Android): the selected element's
/// outline and a selected door's end handles.
pub fn show_outlines(ui: &MainWindow, s: &State) {
    let paths = look(ui, s, |session, cx| {
        session
            .tool_view(cx)
            .map(|v| hosted::overlay_paths(&v, &session.map_marks(false)))
    });
    let paths = paths.unwrap_or_default();
    ui.global::<MapState>().set_draft_dots(paths.dots);
    ui.global::<MapState>().set_highlight_path(paths.highlight);
}

/// Marks overlapping walls red and narrow doors orange and sums them up
/// (while Wall check is on), as the session finds them.
pub fn show_overlaps(ui: &MainWindow, s: &State) {
    let map_state = ui.global::<MapState>();
    let status_state = ui.global::<StatusState>();
    if !ui.global::<ViewState>().get_wall_check() {
        map_state.set_overlap_path(SharedString::new());
        map_state.set_narrow_path(SharedString::new());
        status_state.set_overlap_count(0);
        status_state.set_wall_issues(false);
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
    map_state.set_overlap_path(path.into());
    map_state.set_narrow_path(narrow_path.into());
    status_state.set_overlap_count(i32::try_from(issues.overlaps.len()).unwrap_or(i32::MAX));
    status_state.set_wall_issues(!issues.overlaps.is_empty() || !issues.narrow.is_empty());
    status_state.set_overlap_summary(issues.summary.into());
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
    map_state.set_issue_badges(ModelRc::new(VecModel::from(badges)));
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    ui.global::<StatusState>()
        .on_next_wall_issue(action(ui, state, |ui, s| {
            send(ui, s, Intent::NextWallIssue);
        }));
    ui.global::<StatusState>()
        .on_fix_overlaps(action(ui, state, |ui, s| {
            send(ui, s, Intent::FixOverlaps);
        }));
    ui.global::<EditState>()
        .on_confirm(action(ui, state, |ui, s| {
            hosted::key(ui, s, ToolKey::Enter);
        }));
}
