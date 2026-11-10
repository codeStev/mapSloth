//! Undo/redo, view and selection commands (toolbar buttons and shortcuts).

use mapsloth_application::selection;
use mapsloth_domain::{command::CommandError, geometry::Point};

use crate::{MainWindow, Shared, State, Tool, action, input::Gesture, with_state};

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
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    for redo in [false, true] {
        let step = action(ui, state, move |_, s| {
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

    ui.on_fit_view(action(ui, state, |_, s| s.camera = None));

    ui.on_select_all(action(ui, state, |_, s| {
        let all = selection::all_visible(s.document.scene());
        s.selection.set(all);
        s.status = s.selection_status();
    }));

    ui.on_cancel(action(ui, state, |ui, s| {
        if s.document.editor().in_transaction() {
            if let Err(e) = s.document.editor_mut().rollback_transaction() {
                s.status = format!("Could not cancel: {e}");
            } else {
                s.status = "Move cancelled".into();
            }
        } else if ui.get_tool() == Tool::Place {
            ui.set_tool(Tool::Select);
            s.status = "Select tool".into();
        } else {
            s.selection.clear();
            s.status = s.selection_status();
        }
        s.gesture = Gesture::None;
        ui.set_box_visible(false);
    }));

    ui.on_delete_selection(action(ui, state, |_, s| {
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
}
