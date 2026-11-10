//! The Stamp tool and prefab panel: save the selection as a prefab, pick
//! one, turn it and click to place copies (ADR-0034).

use mapsloth_application::{
    ports::PrefabInfo,
    prefabs,
    snap::{self, SnapMode},
};
use mapsloth_domain::{geometry::Point, scene::Scene};
use slint::{ModelRc, SharedString, VecModel};

use crate::{MainWindow, Shared, State, action, with_state};

/// The stored prefabs and the one being stamped.
#[derive(Default)]
pub struct Stamps {
    list: Vec<PrefabInfo>,
    /// Index into `list` and the loaded prefab.
    picked: Option<(usize, Scene)>,
    /// Clockwise turn of new copies, in degrees.
    rotation: f64,
}

fn reload(s: &mut State) {
    match s.services.prefabs.list() {
        Ok(list) => s.stamps.list = list,
        Err(e) => s.status = format!("Could not read the prefabs: {e}"),
    }
    s.stamps.picked = None;
}

fn pick(s: &mut State, index: usize) {
    let Some(info) = s.stamps.list.get(index) else {
        return;
    };
    s.status = match s.services.prefabs.load(&info.key) {
        Ok(prefab) => {
            let text = format!("Click to stamp “{}”", prefab.name);
            s.stamps.picked = Some((index, prefab));
            text
        }
        Err(e) => format!("Could not open the prefab: {e}"),
    };
}

fn save(s: &mut State, name: &str) {
    let name = name.trim();
    let name = if name.is_empty() { "Prefab" } else { name };
    let Some(prefab) = prefabs::capture(
        s.document.scene(),
        &s.selection,
        name,
        s.services.ids.as_mut(),
    ) else {
        s.status = "Select the objects for the prefab first (Select tool)".into();
        return;
    };
    match s.services.prefabs.save(&prefab) {
        Ok(key) => {
            reload(s);
            if let Some(index) = s.stamps.list.iter().position(|p| p.key == key) {
                pick(s, index);
            }
            s.status = format!(
                "Saved prefab “{name}” ({} objects, {} lights) – click to stamp it",
                prefab.objects.len(),
                prefab.lights.len()
            );
        }
        Err(e) => s.status = format!("Could not save the prefab: {e}"),
    }
}

/// A click with the Stamp tool at `world`: places the picked prefab there,
/// snapped unless Ctrl is held.
pub fn place(ui: &MainWindow, s: &mut State, world: Point, ctrl: bool) {
    let mode = if ctrl {
        SnapMode::Off
    } else {
        usize::try_from(ui.get_snap_mode())
            .ok()
            .and_then(|i| SnapMode::ALL.get(i).copied())
            .unwrap_or_default()
    };
    let at = snap::snap_point_on(s.document.scene().grid.kind, world, mode);
    let State {
        services,
        document,
        stamps,
        selection,
        ..
    } = s;
    let Some((_, prefab)) = &stamps.picked else {
        s.status = "Pick a prefab in the Prefabs panel first".into();
        return;
    };
    s.status = match prefabs::stamp(document, services.ids.as_mut(), prefab, at, stamps.rotation) {
        Ok(placed) => {
            selection.set(placed);
            format!("Stamped “{}”", prefab.name)
        }
        Err(e) => format!("Could not stamp the prefab: {e}"),
    };
}

/// Pushes the prefab list into the panel.
pub fn show(ui: &MainWindow, s: &State) {
    let names: Vec<SharedString> = s
        .stamps
        .list
        .iter()
        .map(|p| SharedString::from(p.name.as_str()))
        .collect();
    ui.set_prefab_names(ModelRc::new(VecModel::from(names)));
    ui.set_prefab_index(s.stamps.picked.as_ref().map_or(-1, |(i, _)| *i as i32));
    ui.set_prefab_can_save(!s.selection.is_empty());
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    reload(&mut state.borrow_mut());
    ui.on_prefab_saved(with_state(ui, state, |_, s, name: SharedString| {
        save(s, &name)
    }));
    ui.on_prefab_picked(with_state(ui, state, |_, s, index: i32| {
        if let Ok(index) = usize::try_from(index) {
            pick(s, index);
        }
    }));
    ui.on_prefab_deleted(action(ui, state, |_, s| {
        let Some((index, _)) = s.stamps.picked.take() else {
            return;
        };
        let Some(info) = s.stamps.list.get(index).cloned() else {
            return;
        };
        s.status = match s.services.prefabs.remove(&info.key) {
            Ok(()) => format!("Deleted prefab “{}”", info.name),
            Err(e) => format!("Could not delete the prefab: {e}"),
        };
        reload(s);
    }));
    ui.on_prefab_rotation_changed(with_state(ui, state, |_, s, index: i32| {
        s.stamps.rotation = f64::from(index.clamp(0, 3)) * 90.0;
    }));
}
