//! Walls in the Select tool and Wall check: select a wall, drag its
//! points, mark and fix overlaps (the Wall tool is in `mapsloth-tools`).

use std::cell::Ref;

use mapsloth_application::camera::Camera;
use mapsloth_application::{
    snap::SnapMode,
    wall_check::{self, Overlap},
    walls::{self, WallSnap},
};
use mapsloth_domain::scene::DistanceUnit;
use mapsloth_domain::{geometry::Point, id::WallId};
use slint::{ModelRc, SharedString, VecModel};

use mapsloth_plugin_api::ToolKey;

use crate::{
    MainWindow, Shared, State, action, door, fill, generated::IssueBadge, hosted, light, path,
};

/// How close (logical pixels) points snap to walls and clicks hit them.
pub const WALL_REACH: f64 = 8.0;

impl State {
    /// `screen` snapped for walls (Ctrl: grid snapping off, walls still attract).
    pub fn wall_snap(
        &mut self,
        ui: &MainWindow,
        screen: Point,
        ctrl: bool,
        ignore: &[WallId],
    ) -> WallSnap {
        let world = self.screen_to_world(screen);
        let reach = WALL_REACH / self.camera().zoom;
        let mode = if ctrl {
            SnapMode::Off
        } else {
            usize::try_from(ui.get_snap_mode())
                .ok()
                .and_then(|i| SnapMode::ALL.get(i).copied())
                .unwrap_or_default()
        };
        walls::snap_wall_point(self.document.scene(), world, reach, mode, ignore)
    }
}

/// Forgets a selected wall that no longer exists (e.g. after undo).
pub fn retain_selected(s: &mut State) {
    if let Some(id) = s.selection.wall()
        && s.document.scene().wall(id).is_none()
    {
        s.selection.set_wall(None);
    }
}

/// Removes the selected wall. Returns `false` if none is selected.
pub fn delete_selected(s: &mut State) -> bool {
    let Some(id) = s.selection.take_wall() else {
        return false;
    };
    s.status = match walls::remove_wall(s.document.editor_mut(), id) {
        Ok(()) => "Wall deleted".into(),
        Err(e) => format!("Could not delete the wall: {e}"),
    };
    true
}

/// Dots of `radius` logical pixels at `points` (path commands).
fn dots(s: &State, points: &[Point], radius: f64) -> String {
    let Some(camera) = s.camera else {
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
    let scene = s.document.scene();
    let highlight = if let Some(p) = path::highlight(s) {
        p
    } else if let Some(light) = light::highlight(s) {
        light
    } else if let Some(door) = door::highlight(s) {
        door
    } else if let Some(wall) = s.selection.wall().and_then(|id| scene.wall(id)) {
        fill::path(s, &wall.points, false)
    } else if let Some(f) = s.selection.fill().and_then(|id| scene.fill(id)) {
        fill::path(s, &f.polygon, true)
    } else {
        String::new()
    };
    ui.set_highlight_path(highlight.into());
}

/// Walls lying on other walls on the current level, recomputed only when
/// the document changed.
fn overlaps(s: &State) -> Ref<'_, Vec<Overlap>> {
    let key = (
        s.document.generation(),
        s.document.editor().revision(),
        s.document.scene().level.id,
    );
    if s.overlaps.borrow().0 != Some(key) {
        *s.overlaps.borrow_mut() = (Some(key), wall_check::overlaps(s.document.scene()));
    }
    Ref::map(s.overlaps.borrow(), |(_, found)| found)
}

/// Marks overlapping walls red and narrow doors orange and sums them up
/// (while Wall check is on).
pub fn show_overlaps(ui: &MainWindow, s: &State) {
    if !ui.get_wall_check() {
        ui.set_overlap_path(SharedString::new());
        ui.set_narrow_path(SharedString::new());
        ui.set_overlap_count(0);
        ui.set_wall_issues(false);
        return;
    }
    let found = overlaps(s);
    let narrow = wall_check::narrow_doors(s.document.scene());
    let path: String = found
        .iter()
        .map(|o| fill::path(s, &[o.from, o.to], false))
        .collect();
    let narrow_path: String = narrow
        .iter()
        .map(|d| fill::path(s, &[d.from, d.to], false))
        .collect();
    let doors = found.iter().filter(|o| o.blocks_door).count();
    ui.set_overlap_path(path.into());
    ui.set_narrow_path(narrow_path.into());
    ui.set_overlap_count(found.len() as i32);
    ui.set_wall_issues(!found.is_empty() || !narrow.is_empty());
    let mut parts = Vec::new();
    match (found.len(), doors) {
        (0, _) => {}
        (n, 0) => parts.push(format!("{n} overlapping walls")),
        (n, d) => parts.push(format!("{n} overlapping walls ({d} over doors)")),
    }
    match narrow.len() {
        0 => {}
        1 => parts.push("1 door narrower than a cell".into()),
        n => parts.push(format!("{n} doors narrower than a cell")),
    }
    ui.set_overlap_summary(parts.join(" · ").into());

    // Badges with the width at narrow doors; the one "Next" showed is lit.
    let scene = s.document.scene();
    let unit = match &scene.grid.unit {
        DistanceUnit::Feet => "ft".to_string(),
        DistanceUnit::Meters => "m".to_string(),
        DistanceUnit::Other(u) => u.clone(),
    };
    let badges: Vec<IssueBadge> = s
        .camera
        .map(|camera| {
            narrow
                .iter()
                .map(|d| {
                    let mid = Point::new((d.from.x + d.to.x) / 2.0, (d.from.y + d.to.y) / 2.0);
                    let q = camera.world_to_screen(mid, s.map_size);
                    let length = (d.width * scene.grid.cell_size * 10.0).round() / 10.0;
                    IssueBadge {
                        x: q.x as f32,
                        y: q.y as f32,
                        label: format!("{length} {unit}").into(),
                        current: s.wall_issue == Some(mid),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    ui.set_issue_badges(ModelRc::new(VecModel::from(badges)));
}

/// Centers the view on the next Wall check issue after the one shown last
/// (overlaps first, then narrow doors), going round.
fn next_issue(s: &mut State) {
    let spots: Vec<(Point, String)> = {
        let found = overlaps(s);
        let narrow = wall_check::narrow_doors(s.document.scene());
        let mid = |a: Point, b: Point| Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        found
            .iter()
            .map(|o| {
                let what = if o.blocks_door {
                    "Wall over a door"
                } else {
                    "Overlapping wall"
                };
                (mid(o.from, o.to), what.to_string())
            })
            .chain(
                narrow
                    .iter()
                    .map(|d| (mid(d.from, d.to), format!("Door {:.2} cells wide", d.width))),
            )
            .collect()
    };
    if spots.is_empty() {
        s.status = "No wall issues".into();
        return;
    }
    let index = s
        .wall_issue
        .and_then(|p| spots.iter().position(|(q, _)| *q == p))
        .map_or(0, |i| (i + 1) % spots.len());
    let (at, what) = &spots[index];
    let zoom = s.camera.map_or(48.0, |c| c.zoom.max(48.0));
    s.camera = Some(Camera { center: *at, zoom });
    s.wall_issue = Some(*at);
    s.status = format!("Issue {} of {}: {what}", index + 1, spots.len());
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    ui.on_next_wall_issue(action(ui, state, |_, s| next_issue(s)));
    ui.on_fix_overlaps(action(ui, state, |_, s| {
        let State {
            services, document, ..
        } = s;
        s.status = match wall_check::fix_overlaps(document.editor_mut(), services.ids.as_mut()) {
            Ok(0) => "Nothing to fix (overlaps where both walls have doors need a hand)".into(),
            Ok(n) => format!(
                "Removed {n} overlapping wall pieces – doors let light and tokens through again"
            ),
            Err(e) => format!("Could not fix the walls: {e}"),
        };
        s.selection.set_wall(None);
    }));
    ui.on_confirm(action(ui, state, |ui, s| {
        hosted::key(ui, s, ToolKey::Enter);
    }));
}
