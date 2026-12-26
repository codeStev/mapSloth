//! The Layers section of the right dock (ADR-0043) and the levels: the
//! session decides (ADR-0098); this shows its rows and sends intents.

use mapsloth_session::domain::id::LayerId;
use mapsloth_session::{Intent, LAYER_KIND_NAMES, LAYER_KINDS};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{
    MainWindow, Shared, State, action,
    generated::{LayerRow, LevelRow, LevelState, MapState},
    intents::send,
    with_state,
};

fn id_text(id: LayerId) -> SharedString {
    format!("{:032x}", id.0).into()
}

fn parse_id(text: &str) -> Option<LayerId> {
    u128::from_str_radix(text, 16).ok().map(LayerId)
}

/// Pushes the session's layer and level rows when something changed.
pub fn show(ui: &MainWindow, s: &State) {
    let level_state = ui.global::<LevelState>();
    let document = s.session.document();
    let key = (
        document.generation(),
        document.editor().revision(),
        document.object_layer().ok(),
        s.session.levels_revision(),
    );
    if s.shown_layers.get() == Some(key) {
        return;
    }
    s.shown_layers.set(Some(key));
    let rows: Vec<LayerRow> = s
        .session
        .layer_rows()
        .into_iter()
        .map(|l| LayerRow {
            count: l.count.into(),
            id: id_text(l.id),
            name: l.name.into(),
            kind: l.role.into(),
            visible: l.visible,
            locked: l.locked,
            target: l.target,
            holds_objects: true,
            tiles: l.tiles.into(),
        })
        .collect();
    level_state.set_layer_rows(ModelRc::new(VecModel::from(rows)));
    if let Some(layer) = s.session.target_layer() {
        level_state.set_layer_name(layer.name.into());
        level_state.set_layer_kind_index(i32::try_from(layer.kind).unwrap_or(0));
        level_state.set_layer_opacity(layer.opacity as f32);
        level_state.set_layer_tiles(layer.tiles);
        level_state.set_layer_tiles_possible(layer.tiles_possible);
        level_state.set_layer_tiles_note(layer.tiles_note.into());
    }
    level_state.set_can_remove_layer(s.session.can_remove_layer());
    let level_rows = s.session.level_rows();
    // The menu lists levels bottom first, the tree top first.
    let names: Vec<SharedString> = level_rows
        .iter()
        .rev()
        .map(|l| SharedString::from(l.name.as_str()))
        .collect();
    level_state.set_level_names(ModelRc::new(VecModel::from(names)));
    let current = level_rows.iter().find(|l| l.current).map_or(0, |l| l.index);
    let levels: Vec<LevelRow> = level_rows
        .into_iter()
        .map(|l| LevelRow {
            index: i32::try_from(l.index).unwrap_or(0),
            name: l.name.into(),
            meta: l.meta.into(),
            current: l.current,
        })
        .collect();
    let count = i32::try_from(levels.len()).unwrap_or(0);
    level_state.set_level_rows(ModelRc::new(VecModel::from(levels)));
    let current = i32::try_from(current).unwrap_or(0);
    level_state.set_level_index(current);
    // Offer a level other than the current one to move the selection to.
    let pick = level_state.get_move_level_index();
    if count > 1 && (pick == current || !(0..count).contains(&pick)) {
        let above = current + 1;
        level_state.set_move_level_index(if above < count { above } else { above - 2 });
    }
    let fields = s.session.level_fields();
    level_state.set_level_name(fields.name.into());
    level_state.set_level_elevation(fields.elevation.into());
    level_state.set_level_height(fields.height.into());
    level_state.set_level_unit(fields.unit.into());
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    let kinds: Vec<SharedString> = LAYER_KIND_NAMES.iter().map(|n| (*n).into()).collect();
    ui.global::<LevelState>()
        .set_layer_kind_names(ModelRc::new(VecModel::from(kinds)));
    connect_levels(ui, state);
    connect_layers(ui, state);
}

/// An index from the window, if it is one.
fn index(i: i32) -> Option<usize> {
    usize::try_from(i).ok()
}

/// Switching, adding, removing, renaming levels and moving the selection to one.
fn connect_levels(ui: &MainWindow, state: &Shared) {
    let level_state = ui.global::<LevelState>();
    level_state.on_level_switched(with_state(ui, state, |ui, s, i: i32| {
        if let Some(i) = index(i) {
            send(ui, s, Intent::SwitchLevel(i));
        }
    }));
    level_state.on_level_added(action(ui, state, |ui, s| {
        send(ui, s, Intent::AddLevel { below: false });
    }));
    level_state.on_level_added_below(action(ui, state, |ui, s| {
        send(ui, s, Intent::AddLevel { below: true });
    }));
    level_state.on_selection_to_level(with_state(ui, state, |ui, s, i: i32| {
        if let Some(i) = index(i) {
            send(ui, s, Intent::MoveSelectionToLevel(i));
        }
    }));
    let heights = with_state(
        ui,
        state,
        |ui, s, (elevation, height): (SharedString, SharedString)| {
            let intent = Intent::SetLevelHeights {
                elevation: elevation.into(),
                height: height.into(),
            };
            send(ui, s, intent);
        },
    );
    level_state.on_level_heights(move |elevation, height| heights((elevation, height)));
    level_state.on_level_removed(action(ui, state, |ui, s| {
        send(ui, s, Intent::RemoveLevel);
    }));
    // Map › Remove this level's terrain… (asks first).
    level_state.on_level_terrain_removed(action(ui, state, |ui, s| {
        send(ui, s, Intent::RemoveTerrain);
    }));
    level_state.on_level_renamed(with_state(ui, state, |ui, s, name: SharedString| {
        send(ui, s, Intent::RenameLevel(name.into()));
    }));
}

/// Showing, adding, removing, ordering, renaming and targeting layers.
fn connect_layers(ui: &MainWindow, state: &Shared) {
    let level_state = ui.global::<LevelState>();
    level_state.on_layer_visible_toggled(with_state(ui, state, |ui, s, id: SharedString| {
        if let Some(id) = parse_id(&id) {
            send(ui, s, Intent::ToggleLayerVisible(id));
        }
    }));
    level_state.on_layer_locked_toggled(with_state(ui, state, |ui, s, id: SharedString| {
        if let Some(id) = parse_id(&id) {
            send(ui, s, Intent::ToggleLayerLocked(id));
        }
    }));
    ui.global::<MapState>()
        .on_unlock_layer(action(ui, state, |ui, s| {
            if let Some(layer) = s.session.target_layer().filter(|l| l.locked) {
                send(ui, s, Intent::ToggleLayerLocked(layer.id));
            }
        }));
    level_state.on_layer_added(action(ui, state, |ui, s| {
        send(ui, s, Intent::AddLayer);
    }));
    level_state.on_layer_removed(action(ui, state, |ui, s| {
        send(ui, s, Intent::RemoveLayer);
    }));
    level_state.on_layer_moved(with_state(ui, state, |ui, s, steps: i32| {
        send(ui, s, Intent::MoveLayer(steps));
    }));
    level_state.on_layer_renamed(with_state(ui, state, |ui, s, name: SharedString| {
        send(ui, s, Intent::RenameLayer(name.into()));
    }));
    level_state.on_layer_kind_changed(with_state(ui, state, |ui, s, i: i32| {
        if let Some(&kind) = index(i).and_then(|i| LAYER_KINDS.get(i)) {
            send(ui, s, Intent::SetLayerKind(kind));
        }
    }));
    level_state.on_layer_tiles_toggled(with_state(ui, state, |ui, s, on: bool| {
        send(ui, s, Intent::SetLayerTiles(on));
    }));
    level_state.on_layer_opacity_done(with_state(ui, state, |ui, s, opacity: f32| {
        send(ui, s, Intent::SetLayerOpacity(f64::from(opacity)));
    }));
    level_state.on_selection_to_layer(action(ui, state, |ui, s| {
        send(ui, s, Intent::MoveSelectionToLayer);
    }));
    level_state.on_layer_targeted(with_state(ui, state, |ui, s, id: SharedString| {
        if let Some(id) = parse_id(&id) {
            send(ui, s, Intent::TargetLayer(id));
        }
    }));
}
