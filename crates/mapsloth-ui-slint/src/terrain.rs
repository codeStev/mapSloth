//! The Terrain tool: paint terrain slots with a soft brush and assign the
//! picked asset to a slot.

use mapsloth_application::{
    settings::{MAX_BRUSH, MIN_BRUSH},
    terrain::{self, Brush},
};
use mapsloth_domain::{geometry::Point, terrain::SLOTS};
use slint::{ModelRc, SharedString, VecModel};

use crate::{MainWindow, Shared, State, Tool, action};

/// Brush strengths in the strength menu.
const STRENGTHS: [f64; 3] = [0.15, 0.35, 0.8];

fn pick<T: Copy>(options: &[T], index: i32, default: T) -> T {
    usize::try_from(index)
        .ok()
        .and_then(|i| options.get(i).copied())
        .unwrap_or(default)
}

/// The brush radius from the toolbar, in grid cells.
pub fn brush_radius(ui: &MainWindow) -> f64 {
    f64::from(ui.get_brush_radius()).clamp(MIN_BRUSH, MAX_BRUSH)
}

/// A circle of the brush's size around the cursor while a brush tool is on.
pub fn show_brush(ui: &MainWindow, s: &State) {
    let brush_tool = matches!(ui.get_tool(), Tool::Terrain | Tool::Scatter | Tool::Liquid);
    let (Some((p, _)), Some(camera), true) = (s.hover, s.camera, brush_tool) else {
        ui.set_brush_path(SharedString::new());
        return;
    };
    let r = brush_radius(ui) * camera.zoom;
    ui.set_brush_path(
        format!(
            "M {:.1} {:.1} A {r:.1} {r:.1} 0 1 0 {:.1} {:.1} A {r:.1} {r:.1} 0 1 0 {:.1} {:.1}",
            p.x - r,
            p.y,
            p.x + r,
            p.y,
            p.x - r,
            p.y
        )
        .into(),
    );
}

/// The brush from the toolbar at `center`; Shift paints slot 1 (the base).
fn brush(ui: &MainWindow, center: Point, shift: bool) -> Brush {
    Brush {
        center,
        radius: brush_radius(ui),
        slot: if shift {
            0
        } else {
            pick(&[0, 1, 2, 3], ui.get_terrain_slot(), 0)
        },
        strength: pick(&STRENGTHS, ui.get_brush_strength(), 0.35),
    }
}

/// Starts a stroke at `world` (one undo step until [`end_stroke`]).
pub fn start_stroke(ui: &MainWindow, s: &mut State, world: Point, shift: bool) {
    s.document.editor_mut().begin_transaction("paint terrain");
    dab(ui, s, world, shift);
}

/// Continues the stroke from `from` to `to`, with dabs a quarter brush apart.
pub fn continue_stroke(ui: &MainWindow, s: &mut State, from: Point, to: Point, shift: bool) {
    let spacing = (brush(ui, to, shift).radius * 0.25).max(0.05);
    let length = (to.x - from.x).hypot(to.y - from.y);
    let steps = (length / spacing).ceil().max(1.0) as usize;
    for i in 1..=steps {
        let t = i as f64 / steps as f64;
        let p = Point::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
        dab(ui, s, p, shift);
    }
}

/// Ends the stroke.
pub fn end_stroke(s: &mut State) {
    s.document.editor_mut().commit_transaction();
    s.status = "Painted terrain".into();
}

fn dab(ui: &MainWindow, s: &mut State, at: Point, shift: bool) {
    if let Err(e) = terrain::paint(s.document.editor_mut(), brush(ui, at, shift)) {
        s.status = format!("Could not paint: {e}");
    }
}

/// Pushes the slot names for the slot menu.
pub fn show(ui: &MainWindow, s: &State) {
    let slots = s.document.scene().terrain.as_ref().map(|t| t.slots.clone());
    // Only when the slots changed: this runs on every refresh.
    if s.shown_slots.borrow().as_ref() == Some(&slots) {
        return;
    }
    *s.shown_slots.borrow_mut() = Some(slots.clone());
    let names: Vec<SharedString> = (0..SLOTS)
        .map(|i| {
            let name = slots
                .as_ref()
                .and_then(|slots| slots[i].clone())
                .map(|hash| {
                    s.assets
                        .library
                        .borrow()
                        .asset(&hash)
                        .ok()
                        .flatten()
                        .map_or_else(|| "missing asset".to_string(), |a| a.name)
                })
                .unwrap_or_else(|| "empty".into());
            format!("Slot {}: {name}", i + 1).into()
        })
        .collect();
    ui.set_terrain_slot_names(ModelRc::new(VecModel::from(names)));
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    ui.on_terrain_use_asset(action(ui, state, |ui, s| {
        let Some(asset) = s.selected_asset.clone() else {
            s.status = "Pick a terrain texture in the Assets panel first".into();
            return;
        };
        let slot = pick(&[0, 1, 2, 3], ui.get_terrain_slot(), 0);
        s.status = match terrain::set_slot(s.document.editor_mut(), slot, Some(asset)) {
            Ok(()) => format!(
                "Slot {} uses the picked asset – drag on the map to paint it",
                slot + 1
            ),
            Err(e) => format!("Could not set the terrain texture: {e}"),
        };
    }));
}
