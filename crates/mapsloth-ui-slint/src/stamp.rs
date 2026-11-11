//! The Stamp tool and prefab panel: save the selection as a prefab, pick
//! one, turn it and click to place copies (ADR-0034).

use mapsloth_application::{
    bake::{BakeOptions, bake_transparent},
    ports::{AssetLookup, PrefabInfo},
    prefabs,
    snap::{self, SnapMode},
};
use mapsloth_domain::{geometry::Point, id::LightId, scene::Scene};
use slint::{Image, ModelRc, SharedString, VecModel};

use crate::{
    MainWindow, Shared, State, Tool, action, assets::slint_image, generated::PrefabPart, with_state,
};

/// The stored prefabs and the one being stamped.
#[derive(Default)]
pub struct Stamps {
    list: Vec<PrefabInfo>,
    /// Index into `list` and the loaded prefab.
    picked: Option<(usize, Scene)>,
    /// Clockwise turn of new copies, in degrees.
    rotation: f64,
    /// The picked prefab drawn as an image (panel and map preview).
    preview: Option<Preview>,
}

/// A prefab baked into an image: `origin` is where the prefab's center
/// (the point that goes under the cursor) lies in it, `size` its extent,
/// both in cells.
struct Preview {
    image: Image,
    origin: Point,
    size: Point,
}

/// Largest side of a preview image in pixels.
const PREVIEW_SIDE: f64 = 1024.0;

/// Bakes `prefab` (objects, transparent around them) for the previews.
fn preview(s: &State, prefab: &Scene) -> Option<Preview> {
    let mut min = Point::new(f64::INFINITY, f64::INFINITY);
    let mut max = Point::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
    for o in &prefab.objects {
        let base = s.assets.base_size(&o.asset);
        // The circle around the turned object covers it at any angle.
        let r =
            (base.x * o.transform.scale.x.abs()).hypot(base.y * o.transform.scale.y.abs()) / 2.0;
        let p = o.transform.position;
        min = Point::new(min.x.min(p.x - r), min.y.min(p.y - r));
        max = Point::new(max.x.max(p.x + r), max.y.max(p.y + r));
    }
    if !min.x.is_finite() {
        return None;
    }
    let size = Point::new(max.x - min.x, max.y - min.y);
    let mut view = prefab.clone();
    for o in &mut view.objects {
        o.transform.position = Point::new(
            o.transform.position.x - min.x,
            o.transform.position.y - min.y,
        );
    }
    view.size = size;
    view.terrain = None;
    let ppc = (PREVIEW_SIDE / size.x.max(size.y).max(0.1)).clamp(8.0, 96.0) as u32;
    let baked = bake_transparent(
        &view,
        s.assets.as_ref(),
        s.services.images.as_ref(),
        BakeOptions {
            pixels_per_cell: ppc,
        },
    )
    .ok()?;
    Some(Preview {
        image: slint_image(&baked.image),
        origin: Point::new(-min.x, -min.y),
        size,
    })
}

/// Where a click at `world` stamps: snapped unless Ctrl is held.
fn target(ui: &MainWindow, s: &State, world: Point, ctrl: bool) -> Point {
    let mode = if ctrl {
        SnapMode::Off
    } else {
        usize::try_from(ui.get_snap_mode())
            .ok()
            .and_then(|i| SnapMode::ALL.get(i).copied())
            .unwrap_or_default()
    };
    snap::snap_point_on(s.document.scene().grid.kind, world, mode)
}

fn reload(s: &mut State) {
    match s.services.prefabs.list() {
        Ok(list) => s.stamps.list = list,
        Err(e) => s.status = format!("Could not read the prefabs: {e}"),
    }
    s.stamps.picked = None;
    s.stamps.preview = None;
}

fn pick(s: &mut State, index: usize) {
    let Some(info) = s.stamps.list.get(index) else {
        return;
    };
    s.status = match s.services.prefabs.load(&info.key) {
        Ok(prefab) => {
            let text = format!("Click to stamp “{}”", prefab.name);
            s.stamps.preview = preview(s, &prefab);
            s.stamps.picked = Some((index, prefab));
            // Every pick starts unturned.
            s.stamps.rotation = 0.0;
            text
        }
        Err(e) => format!("Could not open the prefab: {e}"),
    };
}

/// The picked prefab's parts: its assets with their counts, then its
/// lights (the row index matches [`remove_part`]).
fn part_rows(s: &State) -> Vec<PrefabPart> {
    let Some((_, prefab)) = &s.stamps.picked else {
        return Vec::new();
    };
    let mut rows: Vec<PrefabPart> = prefabs::parts(prefab)
        .into_iter()
        .map(|(hash, count)| PrefabPart {
            name: s.assets.name(&hash).into(),
            image: s.assets.thumbnail(&hash).0,
            count: count as i32,
            light: false,
        })
        .collect();
    if !prefab.lights.is_empty() {
        rows.push(PrefabPart {
            name: "Lights".into(),
            image: Image::default(),
            count: prefab.lights.len() as i32,
            light: true,
        });
    }
    rows
}

/// Takes part `index` of [`part_rows`] out of the picked prefab and
/// stores it again.
fn remove_part(s: &mut State, index: usize) {
    let Some((_, prefab)) = &s.stamps.picked else {
        return;
    };
    let mut prefab = prefab.clone();
    let parts = prefabs::parts(&prefab);
    let what = match parts.get(index) {
        Some((hash, _)) => {
            let name = s.assets.name(hash);
            prefabs::remove_part(&mut prefab, Some(hash));
            name
        }
        None if index == parts.len() && !prefab.lights.is_empty() => {
            prefabs::remove_part(&mut prefab, None);
            "its lights".to_string()
        }
        None => return,
    };
    match s.services.prefabs.save(&prefab) {
        Ok(_) => {
            s.stamps.preview = preview(s, &prefab);
            if let Some((_, picked)) = s.stamps.picked.as_mut() {
                *picked = prefab;
            }
            s.status = format!("Took {what} out of the prefab");
        }
        Err(e) => s.status = format!("Could not save the prefab: {e}"),
    }
}

fn save(s: &mut State, name: &str) {
    let name = name.trim();
    let name = if name.is_empty() { "Prefab" } else { name };
    // Only a light the user selected comes along, never ones lying nearby.
    let lights: Vec<LightId> = s.selection.light().into_iter().collect();
    let Some(prefab) = prefabs::capture(
        s.document.scene(),
        &s.selection,
        &lights,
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

/// Drops the picked prefab (Esc). Returns `false` if none was picked.
pub fn deselect(s: &mut State) -> bool {
    s.stamps.preview = None;
    s.stamps.rotation = 0.0;
    s.stamps.picked.take().is_some()
}

/// A click with the Stamp tool at `world`: places the picked prefab there,
/// snapped unless Ctrl is held.
pub fn place(ui: &MainWindow, s: &mut State, world: Point, ctrl: bool) {
    let at = target(ui, s, world, ctrl);
    let State {
        services,
        document,
        stamps,
        selection,
        ..
    } = s;
    let Some((_, prefab)) = &stamps.picked else {
        s.status = "Pick a prefab in the tool panel first".into();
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

    // The picked prefab: in the panel, and following the cursor on the map
    // where (and how turned) a click would stamp it.
    ui.set_prefab_parts(ModelRc::new(VecModel::from(part_rows(s))));
    let preview = s.stamps.preview.as_ref();
    ui.set_stamp_has_image(preview.is_some());
    let Some(p) = preview else {
        ui.set_stamp_visible(false);
        return;
    };
    ui.set_stamp_image(p.image.clone());
    ui.set_stamp_width(p.size.x as f32);
    ui.set_stamp_height(p.size.y as f32);
    ui.set_stamp_origin_x(p.origin.x as f32);
    ui.set_stamp_origin_y(p.origin.y as f32);
    ui.set_stamp_turn(s.stamps.rotation as f32);
    let on_map = s
        .hover
        .zip(s.camera)
        .filter(|_| ui.get_tool() == Tool::Stamp);
    ui.set_stamp_visible(on_map.is_some());
    if let Some(((screen, ctrl), camera)) = on_map {
        let world = camera.screen_to_world(screen, s.map_size);
        let at = camera.world_to_screen(target(ui, s, world, ctrl), s.map_size);
        ui.set_stamp_x(at.x as f32);
        ui.set_stamp_y(at.y as f32);
        ui.set_stamp_cell_pixels(camera.zoom as f32);
    }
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
    ui.on_prefab_part_removed(with_state(ui, state, |_, s, index: i32| {
        if let Ok(index) = usize::try_from(index) {
            remove_part(s, index);
        }
    }));
    ui.on_stamp_turned(with_state(ui, state, |_, s, degrees: f32| {
        let turned = (s.stamps.rotation + f64::from(degrees)).rem_euclid(360.0);
        // Land exactly on whole degrees near 0/90/180/270 after many small turns.
        s.stamps.rotation = if (turned - turned.round()).abs() < 1e-6 {
            turned.round() % 360.0
        } else {
            turned
        };
        s.status = format!("Stamps turned {:.0}°", s.stamps.rotation);
    }));
}
