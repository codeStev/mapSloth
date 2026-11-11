//! Undo/redo, view and selection commands (toolbar buttons and shortcuts).

use mapsloth_application::selection;
use mapsloth_domain::{
    color::Color,
    command::{CommandError, ResizeMapCommand, SetDarknessCommand, SetGridCommand},
    geometry::Point,
    scene::{Grid, GridKind},
};

use crate::{
    MainWindow, Shared, State, Tool, action, door, fill, hosted, input::Gesture, light, note, path,
    portal, stamp, wall, with_state,
};
use mapsloth_plugin_api::ToolKey;

/// Runs a selection edit and reports the outcome in the status bar.
fn edit_selection(
    s: &mut State,
    done: &str,
    f: impl FnOnce(&mut State) -> Result<(), CommandError>,
) {
    if s.selection.is_empty() {
        s.status = "Nothing selected".into();
        return;
    }
    s.status = match f(s) {
        Ok(()) => format!("{done} – {}", s.selection_status()),
        Err(e) => format!("Could not edit the selection: {e}"),
    };
}

/// After undo/redo the selected objects may be gone or hidden.
fn after_history_step(s: &mut State) {
    let scene = s.document.scene().clone();
    s.selection.retain_visible(&scene);
    fill::retain_selected(s);
    wall::retain_selected(s);
    door::retain_selected(s);
    light::retain_selected(s);
    note::retain_selected(s);
    path::retain_selected(s);
    portal::retain_selected(s);
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    for redo in [false, true] {
        let step = action(ui, state, move |ui, s| {
            hosted::settle(ui, s);
            let editor = s.document.editor_mut();
            let label = if redo {
                editor.redo_label()
            } else {
                editor.undo_label()
            };
            let result = if redo { editor.redo() } else { editor.undo() };
            let verb = if redo { "redo" } else { "undo" };
            s.status = match (result, label) {
                (Ok(true), Some(label)) => {
                    format!("{} {label}", if redo { "Redid" } else { "Undid" })
                }
                (Ok(_), _) => format!("Nothing to {verb}"),
                (Err(e), _) => format!("Could not {verb}: {e}"),
            };
            after_history_step(s);
        });
        if redo {
            ui.on_redo(step);
        } else {
            ui.on_undo(step);
        }
    }

    ui.on_grid_kind_changed(with_state(ui, state, |_, s, index: i32| {
        let kind = match index {
            1 => GridKind::HexRow,
            2 => GridKind::HexColumn,
            3 => GridKind::None,
            _ => GridKind::Square,
        };
        if s.document.scene().grid.kind == kind {
            return;
        }
        let grid = Grid {
            kind,
            ..s.document.scene().grid.clone()
        };
        s.status = match s.document.editor_mut().execute(&SetGridCommand { grid }) {
            Ok(()) => "Grid changed".into(),
            Err(e) => format!("Could not change the grid: {e}"),
        };
    }));

    let resize = with_state(ui, state, |_, s, (width, height): (i32, i32)| {
        let size = Point::new(f64::from(width), f64::from(height));
        if s.document.scene().size == size {
            return;
        }
        s.status = match s.document.editor_mut().execute(&ResizeMapCommand::to(size)) {
            Ok(()) => {
                s.camera = None;
                format!("Map resized to {width} × {height} cells")
            }
            Err(e) => format!("Could not resize the map: {e}"),
        };
    });
    ui.on_map_resized(move |width, height| resize((width, height)));

    ui.on_darkness_changed(with_state(ui, state, |_, s, index: i32| {
        let Some(&darkness) = usize::try_from(index).ok().and_then(|i| DARKNESS.get(i)) else {
            return;
        };
        if s.document.scene().darkness == darkness {
            return;
        }
        s.status = match s
            .document
            .editor_mut()
            .execute(&SetDarknessCommand { darkness })
        {
            Ok(()) => "Darkness changed (used by Foundry and Universal VTT exports)".into(),
            Err(e) => format!("Could not change the darkness: {e}"),
        };
    }));

    ui.on_tool_changed(action(ui, state, |ui, s| {
        hosted::switched(ui, s);
        s.status = ui.get_tool_help().to_string();
        // A new tool starts fresh: what was selected only stays where the
        // tool works on it (objects for Select and Stamp, a wall for the
        // Wall tool, …).
        let tool = ui.get_tool();
        if !matches!(tool, Tool::Select | Tool::Stamp) {
            s.selection.clear();
        }
        if !matches!(tool, Tool::Select | Tool::Wall) {
            s.selection.set_wall(None);
        }
        if !matches!(tool, Tool::Select | Tool::Door) {
            s.selection.set_door(None);
        }
        // Stamp saves a selected light into a new prefab.
        if !matches!(tool, Tool::Select | Tool::Light | Tool::Stamp) {
            s.selection.set_light(None);
        }
        if !matches!(tool, Tool::Select | Tool::Note) {
            s.selection.set_note(None);
        }
        if !matches!(tool, Tool::Select | Tool::Portal) {
            s.selection.set_portal(None);
        }
        if !matches!(tool, Tool::Select | Tool::Path) {
            s.selection.set_path(None);
        }
        if tool != Tool::Select {
            s.selection.set_fill(None);
        }
    }));

    ui.on_fit_view(action(ui, state, |_, s| s.camera = None));

    ui.on_select_all(action(ui, state, |_, s| {
        let all = selection::all_visible(s.document.scene());
        s.selection.set(all);
        s.status = s.selection_status();
    }));

    ui.on_cancel(action(ui, state, |ui, s| {
        ui.set_guide_v_visible(false);
        ui.set_guide_h_visible(false);
        if hosted::key(ui, s, ToolKey::Escape) {
            return;
        }
        if s.document.editor().in_transaction() {
            if let Err(e) = s.document.editor_mut().rollback_transaction() {
                s.status = format!("Could not cancel: {e}");
            } else {
                s.status = "Cancelled".into();
            }
            // A drag from the browser continues until release, without a preview.
            if let Gesture::DropAsset { asset, .. } = &s.gesture {
                s.gesture = Gesture::DropAsset {
                    asset: asset.clone(),
                    placed: None,
                    cancelled: true,
                };
                return;
            }
        } else if s.portal_draft.is_some() {
            s.portal_draft = None;
            s.status = "Portal cancelled".into();
        } else if !s.path_draft.is_empty() {
            s.path_draft.clear();
            s.status = "Path cancelled".into();
        } else if !s.wall_draft.is_empty() {
            s.wall_draft.clear();
            s.status = "Wall cancelled".into();
        } else if !s.fill_draft.is_empty() {
            s.fill_draft.clear();
            s.status = "Polygon cancelled".into();
        } else if ui.get_tool() == Tool::Stamp && stamp::deselect(s) {
            s.status = "No prefab picked – Esc again leaves the Stamp tool".into();
        } else if matches!(
            ui.get_tool(),
            Tool::Place
                | Tool::Fill
                | Tool::Wall
                | Tool::Door
                | Tool::Light
                | Tool::Note
                | Tool::Terrain
                | Tool::Scatter
                | Tool::Liquid
                | Tool::Path
                | Tool::Portal
                | Tool::Stamp
        ) {
            ui.set_tool(Tool::Select);
            s.status = "Select tool".into();
        } else {
            s.selection.clear();
            s.selection.set_fill(None);
            s.selection.set_wall(None);
            s.selection.set_door(None);
            s.selection.set_light(None);
            s.selection.set_note(None);
            s.selection.set_path(None);
            s.selection.set_portal(None);
            s.status = s.selection_status();
        }
        s.gesture = Gesture::None;
        ui.set_box_visible(false);
    }));

    ui.on_delete_selection(action(ui, state, |_, s| {
        if s.selection.is_empty()
            && (portal::delete_selected(s)
                || path::delete_selected(s)
                || note::delete_selected(s)
                || light::delete_selected(s)
                || door::delete_selected(s)
                || wall::delete_selected(s)
                || fill::delete_selected(s))
        {
            return;
        }
        let n = s.selection.ids().len();
        edit_selection(
            s,
            &format!("Deleted {n} object{}", if n == 1 { "" } else { "s" }),
            |s| {
                let State {
                    document,
                    selection,
                    ..
                } = s;
                selection::delete_selection(document.editor_mut(), selection)
            },
        );
    }));

    ui.on_rotate_selection(with_state(ui, state, |_, s, degrees: f32| {
        edit_selection(s, &format!("Rotated by {degrees}°"), |s| {
            selection::rotate_selection(s.document.editor_mut(), &s.selection, degrees as f64)
        });
    }));

    ui.on_scale_selection(with_state(ui, state, |_, s, factor: f32| {
        edit_selection(
            s,
            if factor > 1.0 {
                "Scaled up"
            } else {
                "Scaled down"
            },
            |s| selection::scale_selection(s.document.editor_mut(), &s.selection, factor as f64),
        );
    }));

    let nudge = with_state(ui, state, |_, s, (dx, dy): (f32, f32)| {
        edit_selection(s, "Moved", |s| {
            let delta = Point::new(dx as f64, dy as f64);
            selection::move_selection(s.document.editor_mut(), &s.selection, delta)
        });
    });
    ui.on_nudge_selection(move |dx, dy| nudge((dx, dy)));

    ui.on_pick_color(with_state(ui, state, |_, s, hex: slint::SharedString| {
        // "" = the asset's original colors.
        let color = Color::from_hex(&hex);
        if light::recolor_selected(s, color) {
            return;
        }
        s.color = color;
        let name = color.map_or("original colors".to_string(), Color::to_hex);
        if s.selection.is_empty() {
            s.status = format!("New colorable objects get {name}");
            return;
        }
        let State {
            document,
            selection,
            assets,
            ..
        } = s;
        s.status = match selection::recolor_selection(
            document.editor_mut(),
            selection,
            assets.as_ref(),
            color,
        ) {
            Ok(0) => "No colorable object selected".into(),
            Ok(1) => format!("Recolored 1 object to {name}"),
            Ok(n) => format!("Recolored {n} objects to {name}"),
            Err(e) => format!("Could not recolor: {e}"),
        };
    }));
}

/// Darkness of the menu entries: daylight, dusk, night, pitch dark.
const DARKNESS: [f64; 4] = [0.0, 0.4, 0.7, 1.0];

/// The menu entry closest to `darkness`.
pub fn darkness_index(darkness: f64) -> i32 {
    DARKNESS
        .iter()
        .enumerate()
        .min_by(|a, b| (a.1 - darkness).abs().total_cmp(&(b.1 - darkness).abs()))
        .map_or(0, |(i, _)| i as i32)
}

/// Shows the map size in the Map size row when it changed (undo, another
/// document), leaving what is being typed alone otherwise.
pub fn show_size(ui: &MainWindow, s: &State) {
    let key = (s.document.generation(), s.document.scene().size);
    if s.shown_size.get() == Some(key) {
        return;
    }
    s.shown_size.set(Some(key));
    ui.set_map_cells_x(key.1.x.round() as i32);
    ui.set_map_cells_y(key.1.y.round() as i32);
    ui.set_new_map_width(key.1.x.round() as i32);
    ui.set_new_map_height(key.1.y.round() as i32);
}
