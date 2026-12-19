//! The Layers section of the right dock (ADR-0043): show or hide layers,
//! choose the layer new objects go on, add, remove, reorder, rename and
//! change layers, move the selection onto one; and switching levels.

use mapsloth_application::{layers, levels, tiles};
use mapsloth_domain::{command::SetLayerCommand, id::LayerId, scene::LayerKind};
use slint::{ModelRc, SharedString, VecModel};

use crate::{
    MainWindow, Shared, State, action,
    generated::{LayerRow, LevelRow},
    wall, with_state,
};

fn id_text(id: LayerId) -> SharedString {
    format!("{:032x}", id.0).into()
}

fn parse_id(text: &str) -> Option<LayerId> {
    u128::from_str_radix(text, 16).ok().map(LayerId)
}

/// Pushes the layer rows when the scene or the target layer changed.
pub fn show(ui: &MainWindow, s: &State) {
    let target = s.session.document().object_layer().ok();
    let key = (
        s.session.document().generation(),
        s.session.document().editor().revision(),
        target,
    );
    if s.shown_layers.get() == Some(key) {
        return;
    }
    s.shown_layers.set(Some(key));
    let scene = s.session.document().scene();
    let rows: Vec<LayerRow> = scene
        .layers
        .iter()
        .rev()
        .map(|l| LayerRow {
            count: count(
                scene.objects.iter().filter(|o| o.layer == l.id).count(),
                scene.fills.iter().filter(|f| f.layer == l.id).count(),
            )
            .into(),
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
            holds_objects: true,
            tiles: if tiles::hidden(l) {
                "hidden tiles"
            } else if tiles::sends_tiles(l) {
                "tiles"
            } else {
                ""
            }
            .into(),
        })
        .collect();
    ui.set_layer_rows(ModelRc::new(VecModel::from(rows)));
    if let Some(layer) = target.and_then(|id| s.session.document().scene().layer(id)) {
        ui.set_layer_name(layer.name.as_str().into());
        ui.set_layer_kind_index(kind_index(layer.kind));
        ui.set_layer_opacity(layer.opacity as f32);
        ui.set_layer_tiles(layer.tiles && layer.kind != LayerKind::Overhead);
        ui.set_layer_tiles_possible(layer.kind != LayerKind::Overhead);
        ui.set_layer_tiles_hidden(layer.kind == LayerKind::Gm);
    }
    ui.set_can_remove_layer(s.session.document().scene().layers.len() > 1);
    let scene = s.session.document().scene();
    let names: Vec<SharedString> = scene
        .levels()
        .iter()
        .map(|l| SharedString::from(l.name.as_str()))
        .collect();
    ui.set_level_names(ModelRc::new(VecModel::from(names)));
    // The tree lists levels top first.
    let unit = wall::unit_label(&scene.grid.unit);
    let levels: Vec<LevelRow> = scene
        .levels()
        .iter()
        .enumerate()
        .rev()
        .map(|(i, l)| LevelRow {
            index: i as i32,
            name: l.name.as_str().into(),
            meta: format!(
                "{}{} {unit}",
                if l.elevation > 0.0 { "+" } else { "" },
                number(l.elevation)
            )
            .into(),
            current: i == scene.level_index,
        })
        .collect();
    ui.set_level_rows(ModelRc::new(VecModel::from(levels)));
    ui.set_level_index(scene.level_index as i32);
    // Offer a level other than the current one to move the selection to.
    let count = scene.levels().len() as i32;
    let pick = ui.get_move_level_index();
    if count > 1 && (pick == scene.level_index as i32 || !(0..count).contains(&pick)) {
        let above = scene.level_index as i32 + 1;
        ui.set_move_level_index(if above < count { above } else { above - 2 });
    }
    ui.set_level_name(scene.level.name.as_str().into());
    ui.set_level_elevation(number(scene.level.elevation).into());
    ui.set_level_height(number(scene.level.height).into());
    ui.set_level_unit(wall::unit_label(&scene.grid.unit).into());
}

/// What a layer holds, e.g. "12 objects", "3 floors", "4 objects · 1 floor".
fn count(objects: usize, floors: usize) -> String {
    let part = |n: usize, one: &str, many: &str| match n {
        0 => None,
        1 => Some(format!("1 {one}")),
        n => Some(format!("{n} {many}")),
    };
    [
        part(objects, "object", "objects"),
        part(floors, "floor", "floors"),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ")
}

/// `v` without needless decimals ("10", "-12.5").
fn number(v: f64) -> String {
    let rounded = (v * 100.0).round() / 100.0;
    format!("{rounded}")
}

/// Roles in the layer menu's order.
const KINDS: [LayerKind; 4] = [
    LayerKind::Raster,
    LayerKind::Objects,
    LayerKind::Overhead,
    LayerKind::Gm,
];

fn kind_index(kind: LayerKind) -> i32 {
    KINDS.iter().position(|k| *k == kind).unwrap_or(0) as i32
}

/// The highlighted layer and its name, for the layer buttons.
fn target(s: &State) -> Option<(LayerId, String)> {
    let id = s.session.document().object_layer().ok()?;
    let name = s.session.document().scene().layer(id)?.name.clone();
    Some((id, name))
}

/// After switching levels: what was selected lives on the old level.
pub fn forget_selection(s: &mut State) {
    s.session.selection_mut().clear();
    s.session.selection_mut().set_fill(None);
    s.session.selection_mut().set_wall(None);
    s.session.selection_mut().set_door(None);
    s.session.selection_mut().set_light(None);
    s.session.selection_mut().set_note(None);
    s.session.selection_mut().set_path(None);
    s.session.selection_mut().set_portal(None);
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    connect_levels(ui, state);
    connect_layers(ui, state);
}

/// Switching, adding, removing, renaming levels and moving the selection to one.
fn connect_levels(ui: &MainWindow, state: &Shared) {
    ui.on_level_switched(with_state(ui, state, |_, s, index: i32| {
        let Some(id) = usize::try_from(index)
            .ok()
            .and_then(|i| s.session.document().scene().levels().get(i).map(|l| l.id))
        else {
            return;
        };
        forget_selection(s);
        s.status = match levels::switch_level(s.session.document_mut().editor_mut(), id) {
            Ok(()) => format!("Level: {}", s.session.document().scene().level.name),
            Err(e) => format!("Could not switch the level: {e}"),
        };
    }));
    ui.on_level_added(action(ui, state, |_, s| {
        let name = format!("Level {}", s.session.document().scene().levels().len() + 1);
        forget_selection(s);
        let State {
            services, session, ..
        } = s;
        s.status = match levels::add_level(
            session.document_mut().editor_mut(),
            services.ids.as_mut(),
            &name,
        ) {
            Ok(_) => format!("Added {name} above – walls and lights stay on their own levels"),
            Err(e) => format!("Could not add a level: {e}"),
        };
    }));
    ui.on_selection_to_level(with_state(ui, state, |_, s, index: i32| {
        let Some(level) = usize::try_from(index).ok().and_then(|i| {
            s.session
                .document()
                .scene()
                .levels()
                .get(i)
                .map(|l| (*l).clone())
        }) else {
            return;
        };
        let what = levels::Moving {
            objects: s.session.selection().ids().to_vec(),
            fills: s.session.selection().fill().into_iter().collect(),
            paths: s.session.selection().path().into_iter().collect(),
            walls: s.session.selection().wall().into_iter().collect(),
            lights: s.session.selection().light().into_iter().collect(),
        };
        if what == levels::Moving::default() {
            s.status = "Select objects, a floor, path, wall or light first".into();
            return;
        }
        if level.id == s.session.document().scene().level.id {
            s.status = format!("Already on {}", level.name);
            return;
        }
        let State {
            services, session, ..
        } = s;
        let (document, selection) = session.document_and_selection_mut();
        s.status = match levels::move_to_level(
            document.editor_mut(),
            services.ids.as_mut(),
            &what,
            level.id,
        ) {
            Ok(n) => {
                // What was selected is on the other level now.
                selection.clear();
                selection.clear_element();
                format!("Moved {n} to {}", level.name)
            }
            Err(e) => format!("Could not move to the level: {e}"),
        };
    }));
    ui.on_level_added_below(action(ui, state, |_, s| {
        let name = format!("Level {}", s.session.document().scene().levels().len() + 1);
        forget_selection(s);
        let State {
            services, session, ..
        } = s;
        s.status = match levels::add_level_below(
            session.document_mut().editor_mut(),
            services.ids.as_mut(),
            &name,
        ) {
            Ok(_) => format!("Added {name} below – set its floor and height under the name"),
            Err(e) => format!("Could not add a level: {e}"),
        };
    }));
    let heights = with_state(
        ui,
        state,
        |_, s, (elevation, height): (SharedString, SharedString)| {
            let parse = |t: &str| t.trim().replace(',', ".").parse::<f64>().ok();
            let (Some(elevation), Some(height)) = (parse(&elevation), parse(&height)) else {
                s.status = "Type numbers for the floor and the height".into();
                // Show the current values again.
                s.shown_layers.set(None);
                return;
            };
            let id = s.session.document().scene().level.id;
            s.status = match levels::set_level_heights(
                s.session.document_mut().editor_mut(),
                id,
                elevation,
                height,
            ) {
                Ok(()) => format!("Floor at {elevation}, {height} high"),
                Err(e) => {
                    s.shown_layers.set(None);
                    format!("Could not change the level: {e}")
                }
            };
        },
    );
    ui.on_level_heights(move |elevation, height| heights((elevation, height)));
    ui.on_level_removed(action(ui, state, |_, s| {
        let id = s.session.document().scene().level.id;
        let name = s.session.document().scene().level.name.clone();
        forget_selection(s);
        s.status = match levels::remove_level(s.session.document_mut().editor_mut(), id) {
            Ok(()) => format!("Removed {name}"),
            Err(e) => format!("Could not remove the level: {e}"),
        };
    }));
    // Map › Remove this level's terrain… (was in the Terrain tool's panel).
    ui.on_level_terrain_removed(action(ui, state, |_, s| {
        let level = s.session.document().scene().level.clone();
        if s.session.document().scene().terrain.is_none() {
            s.status = format!("{} has no terrain", level.name);
            return;
        }
        let answer = rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Warning)
            .set_title("Remove the terrain?")
            .set_description(format!(
                "Removes everything painted with the Terrain tool on the ground of {}. It gets transparent there (levels below show through in VTTs). Undo brings it back.",
                level.name
            ))
            .set_buttons(rfd::MessageButtons::OkCancel)
            .show();
        if answer != rfd::MessageDialogResult::Ok {
            return;
        }
        s.status = match levels::remove_terrain(s.session.document_mut().editor_mut(), level.id) {
            Ok(true) => format!("Removed the terrain of {} – it is transparent now", level.name),
            Ok(false) => format!("{} has no terrain", level.name),
            Err(e) => format!("Could not remove the terrain: {e}"),
        };
    }));
    ui.on_level_renamed(with_state(ui, state, |_, s, name: SharedString| {
        let id = s.session.document().scene().level.id;
        if let Err(e) = levels::rename_level(s.session.document_mut().editor_mut(), id, name.trim())
        {
            s.status = format!("Could not rename the level: {e}");
        }
    }));
}

/// Showing, adding, removing, ordering, renaming and targeting layers.
fn connect_layers(ui: &MainWindow, state: &Shared) {
    ui.on_layer_visible_toggled(with_state(ui, state, |_, s, id: SharedString| {
        let Some(mut layer) =
            parse_id(&id).and_then(|id| s.session.document().scene().layer(id).cloned())
        else {
            return;
        };
        layer.visible = !layer.visible;
        let name = layer.name.clone();
        let shown = layer.visible;
        s.status = match s
            .session
            .document_mut()
            .editor_mut()
            .execute(&SetLayerCommand { layer })
        {
            Ok(()) => format!("{name} {}", if shown { "shown" } else { "hidden" }),
            Err(e) => format!("Could not change the layer: {e}"),
        };
        let scene = s.session.document().scene().clone();
        s.session.selection_mut().retain_visible(&scene);
    }));
    ui.on_layer_added(action(ui, state, |_, s| {
        let above = target(s).map(|(id, _)| id);
        let name = format!("Layer {}", s.session.document().scene().layers.len() + 1);
        let State {
            services, session, ..
        } = s;
        let result = layers::add_layer(
            session.document_mut().editor_mut(),
            services.ids.as_mut(),
            &name,
            LayerKind::Objects,
            above,
        );
        s.status = match result {
            Ok(id) => {
                s.session.document_mut().set_target_layer(id);
                format!("Added {name} – new objects go on it; rename it below")
            }
            Err(e) => format!("Could not add a layer: {e}"),
        };
    }));
    ui.on_layer_removed(action(ui, state, |_, s| {
        let Some((id, name)) = target(s) else { return };
        s.status = match layers::remove_layer(s.session.document_mut().editor_mut(), id) {
            Ok(to) => {
                let into = s
                    .session
                    .document()
                    .scene()
                    .layer(to)
                    .map(|l| l.name.clone());
                s.session.document_mut().set_target_layer(to);
                format!(
                    "Removed {name}; its content is on {}",
                    into.unwrap_or_default()
                )
            }
            Err(e) => format!("Could not remove the layer: {e}"),
        };
    }));
    ui.on_layer_moved(with_state(ui, state, |_, s, steps: i32| {
        let Some((id, name)) = target(s) else { return };
        s.status = match layers::move_layer(s.session.document_mut().editor_mut(), id, steps) {
            Ok(true) if steps > 0 => format!("{name} moved up"),
            Ok(true) => format!("{name} moved down"),
            Ok(false) => format!(
                "{name} is already at the {}",
                if steps > 0 { "top" } else { "bottom" }
            ),
            Err(e) => format!("Could not move the layer: {e}"),
        };
    }));
    ui.on_layer_renamed(with_state(ui, state, |_, s, name: SharedString| {
        let Some((id, _)) = target(s) else { return };
        let name = name.trim().to_string();
        if name.is_empty() {
            return;
        }
        if let Err(e) =
            layers::edit_layer(s.session.document_mut().editor_mut(), id, |l| l.name = name)
        {
            s.status = format!("Could not rename the layer: {e}");
        }
    }));
    ui.on_layer_kind_changed(with_state(ui, state, |_, s, index: i32| {
        let (Some((id, _)), Some(&kind)) = (
            target(s),
            usize::try_from(index).ok().and_then(|i| KINDS.get(i)),
        ) else {
            return;
        };
        if let Err(e) =
            layers::edit_layer(s.session.document_mut().editor_mut(), id, |l| l.kind = kind)
        {
            s.status = format!("Could not change the layer: {e}");
        }
    }));
    ui.on_layer_tiles_toggled(with_state(ui, state, |_, s, on: bool| {
        let Some((id, name)) = target(s) else { return };
        s.status =
            match layers::edit_layer(s.session.document_mut().editor_mut(), id, |l| l.tiles = on) {
                Ok(()) if on => format!("{name}: its objects go to Foundry as tiles"),
                Ok(()) => format!("{name}: its objects are baked into the image"),
                Err(e) => format!("Could not change the layer: {e}"),
            };
    }));
    ui.on_layer_opacity_done(with_state(ui, state, |_, s, opacity: f32| {
        let Some((id, _)) = target(s) else { return };
        let opacity = f64::from(opacity);
        if let Err(e) = layers::edit_layer(s.session.document_mut().editor_mut(), id, |l| {
            l.opacity = opacity
        }) {
            s.status = format!("Could not change the layer: {e}");
        }
    }));
    ui.on_selection_to_layer(action(ui, state, |_, s| {
        let Some((id, name)) = target(s) else { return };
        let objects = s.session.selection().ids().to_vec();
        let fills: Vec<_> = s.session.selection().fill().into_iter().collect();
        if objects.is_empty() && fills.is_empty() {
            s.status = "Select objects or a floor first".into();
            return;
        }
        s.status = match layers::move_to_layer(
            s.session.document_mut().editor_mut(),
            &objects,
            &fills,
            id,
        ) {
            Ok(0) => format!("Already on {name}"),
            Ok(n) => format!("Moved {n} to {name}"),
            Err(e) => format!("Could not move to the layer: {e}"),
        };
    }));
    ui.on_layer_targeted(with_state(ui, state, |_, s, id: SharedString| {
        if let Some(id) = parse_id(&id) {
            s.session.document_mut().set_target_layer(id);
            if let Some(l) = s.session.document().scene().layer(id) {
                s.status = format!("New objects go on {}", l.name);
            }
        }
    }));
}
