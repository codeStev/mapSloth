//! The Liquid tool: paint water, lava, swamp or acid with a soft brush;
//! Shift erases. A drag is one undo step.

use mapsloth_application::fluids::{self, FluidField, LiquidBrush};
use mapsloth_domain::{fluid::FluidKind, geometry::Point};
use mapsloth_plugin_api::{
    Cursor, Handled, Panel, PanelEvent, PointerEvent, PointerPhase, Shape, Tool, ToolContext,
    ToolKey, ToolSettings, ToolView, Widget,
};

use crate::brush::{self, BrushSize};

/// Names of [`FluidKind::BUILT_IN`] in menu order.
const NAMES: [&str; 4] = ["Water", "Lava", "Swamp", "Acid"];

/// A stroke in progress: the kind's field and the last dab.
#[derive(Debug)]
struct Stroke {
    field: FluidField,
    kind: FluidKind,
    erase: bool,
    last: Point,
}

/// Paints liquids.
#[derive(Debug, Default)]
pub struct LiquidTool {
    size: BrushSize,
    /// Index into [`FluidKind::BUILT_IN`].
    kind: usize,
    stroke: Option<Stroke>,
}

impl LiquidTool {
    fn dab(&self, cx: &mut ToolContext, stroke: &mut Stroke, at: Point) {
        let brush = LiquidBrush {
            center: at,
            radius: self.size.radius,
            kind: stroke.kind.clone(),
            erase: stroke.erase,
        };
        if let Err(e) = fluids::paint(cx.editor, cx.ids, &mut stroke.field, &brush) {
            cx.say(format!("Could not paint the liquid: {e}"));
        }
    }
}

impl Tool for LiquidTool {
    fn id(&self) -> &str {
        "mapsloth.liquid"
    }

    fn name(&self) -> &str {
        "Liquid"
    }

    fn shortcut(&self) -> Option<char> {
        Some('l')
    }

    fn hint(&self) -> &str {
        "Drag to paint the liquid; Shift erases. [ and ] change the brush size."
    }

    fn cursor(&self) -> Cursor {
        Cursor::Crosshair
    }

    fn is_brush(&self) -> bool {
        true
    }

    fn deactivate(&mut self, cx: &mut ToolContext) {
        if self.stroke.take().is_some() {
            cx.editor.commit_transaction();
        }
        self.size.cursor = None;
    }

    fn key(&mut self, cx: &mut ToolContext, key: ToolKey) -> Handled {
        if key == ToolKey::Escape && self.stroke.take().is_some() {
            let message = match cx.editor.rollback_transaction() {
                Ok(()) => "Cancelled".to_string(),
                Err(e) => format!("Could not cancel: {e}"),
            };
            cx.say(message);
            return Handled::Yes;
        }
        self.size.key(key)
    }

    fn pointer(&mut self, cx: &mut ToolContext, event: &PointerEvent) {
        self.size.cursor = Some(event.world);
        match event.phase {
            PointerPhase::Press => {
                let kind = FluidKind::BUILT_IN
                    .get(self.kind)
                    .cloned()
                    .unwrap_or(FluidKind::Water);
                let mut stroke = Stroke {
                    field: FluidField::of_kind(cx.scene(), &kind),
                    kind,
                    erase: event.modifiers.shift,
                    last: event.world,
                };
                cx.editor.begin_transaction("paint liquid");
                self.dab(cx, &mut stroke, event.world);
                self.stroke = Some(stroke);
            }
            PointerPhase::Drag => {
                let Some(mut stroke) = self.stroke.take() else {
                    return;
                };
                let spacing = (self.size.radius * 0.25).max(0.1);
                let from = stroke.last;
                if (event.world.x - from.x).hypot(event.world.y - from.y) >= spacing {
                    for p in brush::along(from, event.world, spacing) {
                        self.dab(cx, &mut stroke, p);
                    }
                    stroke.last = event.world;
                }
                self.stroke = Some(stroke);
            }
            PointerPhase::Release => {
                if self.stroke.take().is_some() {
                    cx.editor.commit_transaction();
                    cx.say("Painted liquid – Shift-drag erases");
                }
            }
            PointerPhase::Hover => {}
        }
    }

    fn overlay(&self, view: &ToolView) -> Vec<Shape> {
        vec![self.size.outline(view)]
    }

    fn panel(&self, _view: &ToolView) -> Panel {
        Panel {
            widgets: vec![
                Widget::Caption("Liquid".into()),
                Widget::Menu {
                    id: "kind".into(),
                    options: NAMES.iter().map(|n| n.to_string()).collect(),
                    selected: self.kind,
                },
                self.size.slider(),
            ],
        }
    }

    fn panel_event(&mut self, _cx: &mut ToolContext, event: &PanelEvent) {
        match event {
            PanelEvent::Menu { id, index } if id == "kind" && *index < NAMES.len() => {
                self.kind = *index;
            }
            PanelEvent::Slider { id, value } => {
                self.size.slid(id, *value);
            }
            _ => {}
        }
    }

    fn settings(&self) -> ToolSettings {
        let mut s = ToolSettings::new();
        self.size.save(&mut s);
        s.insert("kind".into(), self.kind.to_string());
        s
    }

    fn restore(&mut self, settings: &ToolSettings) {
        self.size.restore(settings);
        if let Some(i) = brush::option(&NAMES, settings, "kind") {
            self.kind = i;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Harness;

    #[test]
    fn a_drag_paints_the_chosen_liquid_and_shift_erases_it() {
        let mut h = Harness::new();
        let mut tool = LiquidTool::default();
        h.panel_event(
            &mut tool,
            PanelEvent::Menu {
                id: "kind".into(),
                index: 1,
            },
        );
        h.drag_from(&mut tool, (5.0, 5.0), (10.0, 5.0));
        assert!(!h.scene().fluids.is_empty());
        assert!(h.scene().fluids.iter().all(|f| f.kind == FluidKind::Lava));
        h.modifiers.shift = true;
        for _ in 0..3 {
            h.drag_from(&mut tool, (4.0, 5.0), (11.0, 5.0));
        }
        assert!(h.scene().fluids.is_empty(), "erased");
        for _ in 0..4 {
            assert!(h.editor.undo().unwrap());
        }
        assert!(h.scene().fluids.is_empty(), "each drag was one step");
    }
}
