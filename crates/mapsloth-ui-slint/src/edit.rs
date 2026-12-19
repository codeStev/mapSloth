//! Undo/redo, view and selection commands (menus, buttons and shortcuts).

use mapsloth_application::{
    arrange::{self, Arrange},
    map_size::{self, Side},
    prefabs,
    selection::{self, SelectionColor},
};
use mapsloth_domain::{
    color::Color,
    command::{CommandError, ResizeMapCommand, SetDarknessCommand, SetGridCommand},
    geometry::Point,
    scene::{Grid, GridKind},
};

use crate::{
    MainWindow, Shared, State, action, door, files, fill, hosted, input::Gesture, light, note,
    path, portal, wall, with_state,
};
use mapsloth_plugin_api::ToolKey;

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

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
    let scene = s.session.document().scene().clone();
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
    connect_history(ui, state);
    connect_map_settings(ui, state);
    connect_view(ui, state);
    connect_selection(ui, state);
    connect_clipboard(ui, state);
    connect_color(ui, state);
}

/// Undo and redo.
fn connect_history(ui: &MainWindow, state: &Shared) {
    for redo in [false, true] {
        let step = action(ui, state, move |ui, s| {
            hosted::settle(ui, s);
            let editor = s.session.document_mut().editor_mut();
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
}

/// Grid, map size and darkness.
fn connect_map_settings(ui: &MainWindow, state: &Shared) {
    ui.on_grid_kind_changed(with_state(ui, state, |_, s, index: i32| {
        let kind = match index {
            1 => GridKind::HexRow,
            2 => GridKind::HexColumn,
            3 => GridKind::None,
            _ => GridKind::Square,
        };
        if s.session.document().scene().grid.kind == kind {
            return;
        }
        let grid = Grid {
            kind,
            ..s.session.document().scene().grid.clone()
        };
        s.status = match s
            .session
            .document_mut()
            .editor_mut()
            .execute(&SetGridCommand { grid })
        {
            Ok(()) => "Grid changed".into(),
            Err(e) => format!("Could not change the grid: {e}"),
        };
    }));

    let edge = with_state(ui, state, |_, s, (side, cells): (i32, i32)| {
        let side = match side {
            0 => Side::Left,
            1 => Side::Right,
            2 => Side::Top,
            _ => Side::Bottom,
        };
        let scene = s.session.document().scene();
        let (size, offset) = map_size::change(scene.size, side, f64::from(cells));
        if cells < 0 {
            let outside = map_size::outside(scene, size, offset);
            if !outside.is_empty() && !files::confirm_outside(&outside.describe()) {
                s.status = "The map keeps its size".into();
                return;
            }
        }
        s.status = match s
            .session
            .document_mut()
            .editor_mut()
            .execute(&ResizeMapCommand::shifted(size, offset))
        {
            Ok(()) => {
                // The view moves with the content, so what was on screen stays.
                if let Some(camera) = s.camera.as_mut() {
                    camera.center =
                        Point::new(camera.center.x + offset.x, camera.center.y + offset.y);
                }
                let what = if cells > 0 { "Added" } else { "Removed" };
                let n = cells.unsigned_abs();
                let unit = match (side, n) {
                    (Side::Left | Side::Right, 1) => "column",
                    (Side::Left | Side::Right, _) => "columns",
                    (_, 1) => "row",
                    _ => "rows",
                };
                format!(
                    "{what} {n} {unit}; the map is {} × {} cells",
                    size.x, size.y
                )
            }
            Err(e) => format!("Could not change the map's size: {e}"),
        };
    });
    ui.on_map_edge(move |side, cells| edge((side, cells)));

    ui.on_darkness_changed(with_state(ui, state, |_, s, index: i32| {
        let Some(&darkness) = usize::try_from(index).ok().and_then(|i| DARKNESS.get(i)) else {
            return;
        };
        if s.session.document().scene().darkness == darkness {
            return;
        }
        s.status = match s
            .session
            .document_mut()
            .editor_mut()
            .execute(&SetDarknessCommand { darkness })
        {
            Ok(()) => "Darkness changed (used by Foundry and Universal VTT exports)".into(),
            Err(e) => format!("Could not change the darkness: {e}"),
        };
    }));
}

/// Tool switches and fitting the view.
fn connect_view(ui: &MainWindow, state: &Shared) {
    ui.on_tool_changed(action(ui, state, |ui, s| {
        if hosted::switched(ui, s) {
            s.status = ui.get_tool_help().to_string();
        }
    }));

    ui.on_fit_view(action(ui, state, |_, s| s.camera = None));
}

/// Selecting, cancelling, deleting, transforming and arranging the selection.
fn connect_selection(ui: &MainWindow, state: &Shared) {
    ui.on_select_all(action(ui, state, |_, s| {
        let all = selection::all_visible(s.session.document().scene());
        s.selection.set(all);
        s.status = s.selection_status();
    }));

    ui.on_cancel(action(ui, state, |ui, s| {
        ui.set_guide_v_visible(false);
        ui.set_guide_h_visible(false);
        if hosted::key(ui, s, ToolKey::Escape) {
            // The rule for every tool: a second Esc leaves it.
            if !hosted::in_select(ui) {
                let name = hosted::tool_name(ui, s);
                s.status = format!("{} – Esc again leaves the {name} tool", s.status);
            }
            return;
        }
        if s.session.document().editor().in_transaction() {
            if let Err(e) = s.session.document_mut().editor_mut().rollback_transaction() {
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
        } else if !hosted::in_select(ui) {
            let name = hosted::tool_name(ui, s);
            hosted::leave(ui);
            s.status = format!("Left the {name} tool – Select tool");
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

    ui.on_delete_selection(action(ui, state, |ui, s| {
        // The active tool first (e.g. taking back the Break tool's last point).
        if hosted::key(ui, s, ToolKey::Delete) {
            return;
        }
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
                    session, selection, ..
                } = s;
                selection::delete_selection(session.document_mut().editor_mut(), selection)
            },
        );
    }));

    ui.on_rotate_selection(with_state(ui, state, |_, s, degrees: f32| {
        edit_selection(s, &format!("Rotated by {degrees}°"), |s| {
            selection::rotate_selection(
                s.session.document_mut().editor_mut(),
                &s.selection,
                degrees as f64,
            )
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
            |s| {
                selection::scale_selection(
                    s.session.document_mut().editor_mut(),
                    &s.selection,
                    factor as f64,
                )
            },
        );
    }));

    let nudge = with_state(ui, state, |_, s, (dx, dy): (f32, f32)| {
        edit_selection(s, "Moved", |s| {
            let delta = Point::new(dx as f64, dy as f64);
            selection::move_selection(s.session.document_mut().editor_mut(), &s.selection, delta)
        });
    });
    ui.on_nudge_selection(move |dx, dy| nudge((dx, dy)));

    ui.on_arrange_selection(with_state(ui, state, |_, s, how: i32| {
        let how = match how {
            0 => Arrange::Backward,
            1 => Arrange::Forward,
            2 => Arrange::ToBack,
            _ => Arrange::ToFront,
        };
        if s.selection.is_empty() {
            s.status = "Select objects to move them back or forward".into();
            return;
        }
        let ids = s.selection.ids().to_vec();
        let State {
            session, assets, ..
        } = s;
        let result = arrange::arrange(
            session.document_mut().editor_mut(),
            assets.as_ref(),
            &ids,
            how,
        );
        s.status = match (result, how) {
            (Ok(0), Arrange::Backward | Arrange::Forward) => {
                "Nothing overlapping to move past".into()
            }
            (Ok(0), _) => "Already there".into(),
            (Ok(_), Arrange::Backward) => "Moved one step back".into(),
            (Ok(_), Arrange::Forward) => "Moved one step forward".into(),
            (Ok(_), Arrange::ToBack) => "Moved to the back (above floors and terrain)".into(),
            (Ok(_), Arrange::ToFront) => "Moved to the front".into(),
            (Err(e), _) => format!("Could not reorder: {e}"),
        };
    }));
}

/// Copy, cut and paste.
fn connect_clipboard(ui: &MainWindow, state: &Shared) {
    ui.on_copy_selection(with_state(ui, state, |_, s, cut: bool| {
        if s.selection.is_empty() {
            s.status = "Select objects to copy them".into();
            return;
        }
        let State {
            session,
            selection,
            services,
            ..
        } = s;
        let scene = session.document().scene();
        let center = selection::center(scene, selection);
        let n = selection.ids().len();
        s.clipboard = prefabs::capture(scene, selection, &[], "clipboard", services.ids.as_mut())
            .map(|copy| (copy, center));
        if cut {
            edit_selection(s, &format!("Cut {n} object{}", plural(n)), |s| {
                let State {
                    session, selection, ..
                } = s;
                selection::delete_selection(session.document_mut().editor_mut(), selection)
            });
        } else {
            s.status = format!(
                "Copied {n} object{} – Ctrl+V pastes at the cursor",
                plural(n)
            );
        }
    }));

    ui.on_paste(action(ui, state, |_, s| {
        let Some((copy, from)) = s.clipboard.clone() else {
            s.status = "Nothing to paste – copy objects with Ctrl+C".into();
            return;
        };
        // At the cursor over the map, else a cell off the original spot.
        let at = match s.hover {
            Some((screen, _)) => {
                let size = s.map_size;
                s.camera().screen_to_world(screen, size)
            }
            None => Point::new(from.x + 1.0, from.y + 1.0),
        };
        let Ok(layer) = s.session.document().object_layer() else {
            s.status = "The map has no layer for objects".into();
            return;
        };
        let State {
            session, services, ..
        } = s;
        match prefabs::stamp(
            session.document_mut().editor_mut(),
            layer,
            services.ids.as_mut(),
            &copy,
            at,
            0.0,
        ) {
            Ok(placed) => {
                let n = placed.len();
                s.selection.clear_element();
                s.selection.set(placed);
                s.status = format!("Pasted {n} object{}", plural(n));
            }
            Err(e) => s.status = format!("Could not paste: {e}"),
        }
    }));
}

/// The palette colour.
fn connect_color(ui: &MainWindow, state: &Shared) {
    ui.on_recolor_selected(with_state(ui, state, |_, s, hex: slint::SharedString| {
        recolor_selected(s, Color::from_hex(&hex));
    }));
    ui.on_pick_color(with_state(ui, state, |ui, s, hex: slint::SharedString| {
        // "" = the asset's original colors.
        let color = Color::from_hex(&hex);
        // The active tool may use it itself (e.g. for a Scatter entry).
        if hosted::color_picked(ui, s, color) {
            return;
        }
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
            session,
            selection,
            assets,
            ..
        } = s;
        s.status = match selection::recolor_selection(
            session.document_mut().editor_mut(),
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

/// The inspector's Colour row: shown while selected objects take a
/// colour, with theirs highlighted.
pub fn show_selection_color(ui: &MainWindow, s: &State) {
    let color = selection::selection_color(
        s.session.document().scene(),
        &s.selection,
        s.assets.as_ref(),
    );
    ui.set_inspector_color_shown(color != SelectionColor::Nothing);
    ui.set_inspector_color(
        match color {
            SelectionColor::One(c) => c.map(Color::to_hex).unwrap_or_default(),
            SelectionColor::Mixed | SelectionColor::Nothing => "mixed".into(),
        }
        .into(),
    );
}

/// Recolours the selected objects only (the inspector's Colour row; the
/// library's palette also sets the colour of new objects).
fn recolor_selected(s: &mut State, color: Option<Color>) {
    let name = color.map_or("their own colours".to_string(), Color::to_hex);
    let State {
        session,
        selection,
        assets,
        ..
    } = s;
    s.status = match selection::recolor_selection(
        session.document_mut().editor_mut(),
        selection,
        assets.as_ref(),
        color,
    ) {
        Ok(0) => "Nothing to recolour".into(),
        Ok(1) => format!("Recoloured 1 object to {name}"),
        Ok(n) => format!("Recoloured {n} objects to {name}"),
        Err(e) => format!("Could not recolour: {e}"),
    };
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
    let key = (
        s.session.document().generation(),
        s.session.document().scene().size,
    );
    if s.shown_size.get() == Some(key) {
        return;
    }
    s.shown_size.set(Some(key));
    ui.set_map_cells_x(key.1.x.round() as i32);
    ui.set_map_cells_y(key.1.y.round() as i32);
    ui.set_new_map_width(key.1.x.round() as i32);
    ui.set_new_map_height(key.1.y.round() as i32);
}
