//! The Layers section of the side panel: show or hide layers, choose the
//! layer new objects go on; and switching levels.

use mapsloth_application::levels;
use mapsloth_domain::{command::SetLayerCommand, id::LayerId, scene::LayerKind};
use slint::{ModelRc, SharedString, VecModel};

use crate::{MainWindow, Shared, State, action, generated::LayerRow, with_state};

fn id_text(id: LayerId) -> SharedString {
    format!("{:032x}", id.0).into()
}

fn parse_id(text: &str) -> Option<LayerId> {
    u128::from_str_radix(text, 16).ok().map(LayerId)
}

/// Pushes the layer rows when the scene or the target layer changed.
pub fn show(ui: &MainWindow, s: &State) {
    let target = s.document.object_layer().ok();
    let key = (
        s.document.generation(),
        s.document.editor().revision(),
        target,
    );
    if s.shown_layers.get() == Some(key) {
        return;
    }
    s.shown_layers.set(Some(key));
    let rows: Vec<LayerRow> = s
        .document
        .scene()
        .layers
        .iter()
        .rev()
        .map(|l| LayerRow {
            id: id_text(l.id),
            name: l.name.as_str().into(),
            // What the layer is for, in plain words (its name says which one).
            kind: match l.kind {
                LayerKind::Raster => "floors and terrain",
                LayerKind::Vector => "shapes",
                LayerKind::Objects => "",
                LayerKind::Overhead => "above tokens",
                LayerKind::Gm => "only the GM sees it",
            }
            .into(),
            visible: l.visible,
            target: Some(l.id) == target,
            holds_objects: l.kind.holds_objects(),
        })
        .collect();
    ui.set_layer_rows(ModelRc::new(VecModel::from(rows)));
    let scene = s.document.scene();
    let names: Vec<SharedString> = scene
        .levels()
        .iter()
        .map(|l| SharedString::from(l.name.as_str()))
        .collect();
    ui.set_level_names(ModelRc::new(VecModel::from(names)));
    ui.set_level_index(scene.level_index as i32);
    ui.set_level_name(scene.level.name.as_str().into());
}

/// After switching levels: what was selected lives on the old level.
fn forget_selection(s: &mut State) {
    s.selection.clear();
    s.selection.set_fill(None);
    s.selection.set_wall(None);
    s.selection.set_door(None);
    s.selection.set_light(None);
    s.selection.set_note(None);
    s.selection.set_path(None);
    s.selection.set_portal(None);
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    ui.on_level_switched(with_state(ui, state, |_, s, index: i32| {
        let Some(id) = usize::try_from(index)
            .ok()
            .and_then(|i| s.document.scene().levels().get(i).map(|l| l.id))
        else {
            return;
        };
        forget_selection(s);
        s.status = match levels::switch_level(s.document.editor_mut(), id) {
            Ok(()) => format!("Level: {}", s.document.scene().level.name),
            Err(e) => format!("Could not switch the level: {e}"),
        };
    }));
    ui.on_level_added(action(ui, state, |_, s| {
        let name = format!("Level {}", s.document.scene().levels().len() + 1);
        forget_selection(s);
        let State {
            services, document, ..
        } = s;
        s.status = match levels::add_level(document.editor_mut(), services.ids.as_mut(), &name) {
            Ok(_) => format!("Added {name} above – walls and lights stay on their own levels"),
            Err(e) => format!("Could not add a level: {e}"),
        };
    }));
    ui.on_level_removed(action(ui, state, |_, s| {
        let id = s.document.scene().level.id;
        let name = s.document.scene().level.name.clone();
        forget_selection(s);
        s.portal_draft = None;
        s.status = match levels::remove_level(s.document.editor_mut(), id) {
            Ok(()) => format!("Removed {name}"),
            Err(e) => format!("Could not remove the level: {e}"),
        };
    }));
    ui.on_level_renamed(with_state(ui, state, |_, s, name: SharedString| {
        let id = s.document.scene().level.id;
        if let Err(e) = levels::rename_level(s.document.editor_mut(), id, name.trim()) {
            s.status = format!("Could not rename the level: {e}");
        }
    }));
    ui.on_layer_visible_toggled(with_state(ui, state, |_, s, id: SharedString| {
        let Some(mut layer) = parse_id(&id).and_then(|id| s.document.scene().layer(id).cloned())
        else {
            return;
        };
        layer.visible = !layer.visible;
        let name = layer.name.clone();
        let shown = layer.visible;
        s.status = match s.document.editor_mut().execute(&SetLayerCommand { layer }) {
            Ok(()) => format!("{name} {}", if shown { "shown" } else { "hidden" }),
            Err(e) => format!("Could not change the layer: {e}"),
        };
        let scene = s.document.scene().clone();
        s.selection.retain_visible(&scene);
    }));
    ui.on_layer_targeted(with_state(ui, state, |_, s, id: SharedString| {
        if let Some(id) = parse_id(&id) {
            s.document.set_target_layer(id);
            if let Some(l) = s.document.scene().layer(id) {
                s.status = format!("New objects go on {}", l.name);
            }
        }
    }));
}
