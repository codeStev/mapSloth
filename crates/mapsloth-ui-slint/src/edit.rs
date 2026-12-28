//! Undo/redo, view and selection commands (menus, buttons and shortcuts):
//! the session does them (ADR-0098), this only sends the intents.

use mapsloth_session::app::SelectionColor;
use mapsloth_session::domain::{color::Color, geometry::Point, scene::GridKind};
use mapsloth_session::plugin_api::Handled;
use mapsloth_session::{Arrange, DARKNESS, Intent, Side, darkness_index};
use slint::ComponentHandle;

use crate::{
    MainWindow, Shared, State, action, color_wheel,
    generated::{
        DocumentState, EditState, InspectorState, MapState, PaletteState, ToolState, ViewState,
    },
    hosted,
    input::Gesture,
    intents::{look, send},
    with_state,
};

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
    ui.global::<DocumentState>()
        .on_undo(action(ui, state, |ui, s| {
            send(ui, s, Intent::Undo);
        }));
    ui.global::<DocumentState>()
        .on_redo(action(ui, state, |ui, s| {
            send(ui, s, Intent::Redo);
        }));
}

/// Grid, map size and darkness.
fn connect_map_settings(ui: &MainWindow, state: &Shared) {
    let document_state = ui.global::<DocumentState>();
    document_state.on_grid_kind_changed(with_state(ui, state, |ui, s, index: i32| {
        let kind = match index {
            1 => GridKind::HexRow,
            2 => GridKind::HexColumn,
            3 => GridKind::None,
            _ => GridKind::Square,
        };
        send(ui, s, Intent::SetGridKind(kind));
    }));

    let edge = with_state(ui, state, |ui, s, (side, cells): (i32, i32)| {
        let side = match side {
            0 => Side::Left,
            1 => Side::Right,
            2 => Side::Top,
            _ => Side::Bottom,
        };
        send(ui, s, Intent::ResizeMap { side, cells });
    });
    document_state.on_map_edge(move |side, cells| edge((side, cells)));

    document_state.on_darkness_changed(with_state(ui, state, |ui, s, index: i32| {
        if let Some(&darkness) = usize::try_from(index).ok().and_then(|i| DARKNESS.get(i)) {
            send(ui, s, Intent::SetDarkness(darkness));
        }
    }));
}

/// Tool switches and fitting the view.
fn connect_view(ui: &MainWindow, state: &Shared) {
    ui.global::<ToolState>()
        .on_switched(action(ui, state, |ui, s| {
            // The session says how the tool works.
            hosted::switched(ui, s);
        }));

    ui.global::<ViewState>().on_fit(action(ui, state, |ui, s| {
        send(ui, s, Intent::FitView);
    }));
}

/// Selecting, cancelling, deleting, transforming and arranging the selection.
fn connect_selection(ui: &MainWindow, state: &Shared) {
    let edit_state = ui.global::<EditState>();
    edit_state.on_select_all(action(ui, state, |ui, s| {
        send(ui, s, Intent::SelectAll);
    }));

    edit_state.on_cancel(action(ui, state, |ui, s| {
        // A drag from the browser continues until release, without a
        // preview.
        if send(ui, s, Intent::Cancel) == Handled::Yes || s.session.dragging_asset() {
            return;
        }
        s.gesture = Gesture::None;
        ui.global::<MapState>().set_box_visible(false);
    }));

    edit_state.on_delete(action(ui, state, |ui, s| {
        send(ui, s, Intent::Delete);
    }));

    edit_state.on_rotate(with_state(ui, state, |ui, s, degrees: f32| {
        send(ui, s, Intent::Rotate(f64::from(degrees)));
    }));

    edit_state.on_scale(with_state(ui, state, |ui, s, factor: f32| {
        send(ui, s, Intent::Scale(f64::from(factor)));
    }));

    let nudge = with_state(ui, state, |ui, s, (dx, dy): (f32, f32)| {
        send(
            ui,
            s,
            Intent::Nudge(Point::new(f64::from(dx), f64::from(dy))),
        );
    });
    edit_state.on_nudge(move |dx, dy| nudge((dx, dy)));

    edit_state.on_arrange(with_state(ui, state, |ui, s, how: i32| {
        let how = match how {
            0 => Arrange::Backward,
            1 => Arrange::Forward,
            2 => Arrange::ToBack,
            _ => Arrange::ToFront,
        };
        send(ui, s, Intent::Arrange(how));
    }));
}

/// Copy, cut and paste.
fn connect_clipboard(ui: &MainWindow, state: &Shared) {
    ui.global::<EditState>()
        .on_copy(with_state(ui, state, |ui, s, cut: bool| {
            send(ui, s, Intent::Copy { cut });
        }));

    ui.global::<EditState>()
        .on_paste(action(ui, state, |ui, s| {
            // At the cursor over the map.
            let at = s.hover.map(|(screen, _)| screen);
            send(ui, s, Intent::Paste(at));
        }));
}

/// The palette colour.
fn connect_color(ui: &MainWindow, state: &Shared) {
    ui.global::<InspectorState>().on_recolor(with_state(
        ui,
        state,
        |ui, s, hex: slint::SharedString| {
            send(ui, s, Intent::RecolorSelection(Color::from_hex(&hex)));
        },
    ));
    ui.global::<PaletteState>().on_pick(with_state(
        ui,
        state,
        |ui, s, hex: slint::SharedString| {
            // "" = the asset's original colors.
            send(ui, s, Intent::PickColor(Color::from_hex(&hex)));
        },
    ));
}

/// The inspector's Colour row: shown while selected objects take a
/// colour, with theirs highlighted.
pub fn show_selection_color(ui: &MainWindow, s: &State) {
    let color = look(ui, s, |session, view| session.selection_color(view));
    ui.global::<InspectorState>()
        .set_color_shown(color != SelectionColor::Nothing);
    ui.global::<InspectorState>()
        .set_color(marked(color).into());
}

/// The swatch marked for `color`: "" for the assets' own colours, "mixed"
/// (no swatch) for several or none.
fn marked(color: SelectionColor) -> String {
    match color {
        SelectionColor::One(c) => c.map(Color::to_hex).unwrap_or_default(),
        SelectionColor::Mixed | SelectionColor::Nothing => "mixed".into(),
    }
}

/// The colour marked in the library's palette, on the wheel if it isn't
/// one of the swatches.
pub fn show_palette_color(ui: &MainWindow, s: &State) {
    let color = look(ui, s, |session, view| session.palette_color(view));
    ui.global::<PaletteState>()
        .set_current(marked(color).into());
    color_wheel::show_current(ui, one(color));
}

/// The one colour `color` is, if it is one.
pub fn one(color: SelectionColor) -> Option<Color> {
    match color {
        SelectionColor::One(c) => c,
        SelectionColor::Mixed | SelectionColor::Nothing => None,
    }
}

/// The darkness menu's entry for the map's darkness.
pub fn shown_darkness(s: &State) -> i32 {
    i32::try_from(darkness_index(s.session.document().scene().darkness)).unwrap_or(0)
}

/// Shows the map size in the Map size row when it changed (undo, another
/// document), leaving what is being typed alone otherwise.
pub fn show_size(ui: &MainWindow, s: &State) {
    let document_state = ui.global::<DocumentState>();
    let key = (
        s.session.document().generation(),
        s.session.document().scene().size,
    );
    if s.shown_size.get() == Some(key) {
        return;
    }
    s.shown_size.set(Some(key));
    document_state.set_map_cells_x(key.1.x.round() as i32);
    document_state.set_map_cells_y(key.1.y.round() as i32);
    document_state.set_new_map_width(key.1.x.round() as i32);
    document_state.set_new_map_height(key.1.y.round() as i32);
}
