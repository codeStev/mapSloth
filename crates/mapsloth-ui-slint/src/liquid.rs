//! The Liquid tool: paint water, lava, swamp or acid with a soft brush;
//! Shift erases. A drag is one undo step.

use mapsloth_application::fluids::{self, FluidField, LiquidBrush};
use mapsloth_domain::{fluid::FluidKind, geometry::Point};

use crate::{MainWindow, State};

/// Brush radii (the shared brush size menu), in grid cells.
const RADII: [f64; 5] = [0.5, 1.0, 2.0, 4.0, 8.0];

/// A stroke in progress: the kind's field and the last dab.
pub struct Stroke {
    field: FluidField,
    kind: FluidKind,
    erase: bool,
    last: Point,
}

fn radius(ui: &MainWindow) -> f64 {
    usize::try_from(ui.get_brush_size())
        .ok()
        .and_then(|i| RADII.get(i).copied())
        .unwrap_or(2.0)
}

fn dab(ui: &MainWindow, s: &mut State, stroke: &mut Stroke, at: Point) {
    let brush = LiquidBrush {
        center: at,
        radius: radius(ui),
        kind: stroke.kind.clone(),
        erase: stroke.erase,
    };
    let State {
        services, document, ..
    } = s;
    if let Err(e) = fluids::paint(
        document.editor_mut(),
        services.ids.as_mut(),
        &mut stroke.field,
        &brush,
    ) {
        s.status = format!("Could not paint the liquid: {e}");
    }
}

/// Starts a stroke at `world`.
pub fn start(ui: &MainWindow, s: &mut State, world: Point, erase: bool) -> Stroke {
    let kind = usize::try_from(ui.get_liquid_kind())
        .ok()
        .and_then(|i| FluidKind::BUILT_IN.get(i).cloned())
        .unwrap_or(FluidKind::Water);
    let mut stroke = Stroke {
        field: FluidField::of_kind(s.document.scene(), &kind),
        kind,
        erase,
        last: world,
    };
    s.document.editor_mut().begin_transaction("paint liquid");
    dab(ui, s, &mut stroke, world);
    stroke
}

/// Continues the stroke to `to`, with dabs a quarter brush apart.
pub fn continue_to(ui: &MainWindow, s: &mut State, stroke: &mut Stroke, to: Point) {
    let spacing = (radius(ui) * 0.25).max(0.1);
    let from = stroke.last;
    let length = (to.x - from.x).hypot(to.y - from.y);
    if length < spacing {
        return;
    }
    let steps = (length / spacing).ceil() as usize;
    for i in 1..=steps {
        let t = i as f64 / steps as f64;
        let p = Point::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
        dab(ui, s, stroke, p);
    }
    stroke.last = to;
}

/// Ends the stroke.
pub fn end(s: &mut State) {
    s.document.editor_mut().commit_transaction();
    s.status = "Painted liquid – Shift-drag erases".into();
}
