//! The Liquid tool: paint water, lava, swamp or acid with a soft brush, or
//! erase any liquid (the Mode menu; Shift flips it for one drag); a button
//! removes all liquid of the level. A drag is one undo step.

use mapsloth_application::fluids::{self, FluidField, LiquidBrush, LiquidEraser};
use mapsloth_domain::{fluid::FluidKind, geometry::Point, id::LayerId};
use mapsloth_plugin_api::{
    Cursor, Handled, Panel, PanelEvent, PointerEvent, PointerPhase, Shape, Tool, ToolContext,
    ToolKey, ToolSettings, ToolView, Widget,
};

use crate::{
    brush::{self, BrushSize},
    layer_menu::{self, ChosenLayer},
};

/// Names of [`FluidKind::BUILT_IN`] in menu order.
const NAMES: [&str; 4] = ["Water", "Lava", "Swamp", "Acid"];

/// What a stroke does, with the fields it works on.
#[derive(Debug)]
enum Work {
    /// Paints `kind` on `layer` (its field there).
    Paint {
        field: FluidField,
        kind: FluidKind,
        layer: Option<LayerId>,
    },
    /// Erases every liquid of a layer.
    Erase(LiquidEraser),
}

/// A stroke in progress and its last dab.
#[derive(Debug)]
struct Stroke {
    work: Work,
    last: Point,
}

/// Paints and erases liquids.
#[derive(Debug, Default)]
pub struct LiquidTool {
    size: BrushSize,
    /// Index into [`FluidKind::BUILT_IN`].
    kind: usize,
    /// The Mode menu: erase instead of paint.
    erase: bool,
    /// The layer painted and erased on.
    layer: ChosenLayer,
    stroke: Option<Stroke>,
}

impl LiquidTool {
    fn dab(&self, cx: &mut ToolContext, stroke: &mut Stroke, at: Point) {
        let radius = self.size.radius;
        let result = match &mut stroke.work {
            Work::Paint { field, kind, layer } => {
                let brush = LiquidBrush {
                    center: at,
                    radius,
                    kind: kind.clone(),
                    layer: *layer,
                    erase: false,
                };
                fluids::paint(cx.editor, cx.ids, field, &brush)
            }
            Work::Erase(eraser) => fluids::erase(cx.editor, cx.ids, eraser, at, radius),
        };
        if let Err(e) = result {
            cx.say(format!("Could not change the liquid: {e}"));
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
        Some('9')
    }

    fn group(&self) -> &str {
        "ground"
    }

    fn icon(&self) -> &str {
        "M12 3c-4 6-6 9-6 12a6 6 0 0 0 12 0c0-3-2-6-6-12z"
    }

    fn hint(&self) -> &str {
        "Drag to paint the liquid, or erase in Erase mode (Shift: the other one). [ and ] change the brush size."
    }
    fn touch_hint(&self) -> &str {
        "Drag to paint the liquid, or erase in Erase mode (the pen's button: the other one). The Size slider changes the brush."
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
                // Shift flips the mode for this drag; a pen's eraser end
                // always erases (ADR-0103).
                let erase = self.erase != event.modifiers.shift || event.is_eraser();
                let layer = self.layer.of(cx.scene());
                let work = if erase {
                    Work::Erase(LiquidEraser::of(cx.scene(), layer))
                } else {
                    let kind = FluidKind::BUILT_IN
                        .get(self.kind)
                        .cloned()
                        .unwrap_or(FluidKind::Water);
                    Work::Paint {
                        field: FluidField::of_kind(cx.scene(), &kind, layer),
                        kind,
                        layer,
                    }
                };
                let mut stroke = Stroke {
                    work,
                    last: event.world,
                };
                cx.editor.begin_transaction(if erase {
                    "erase liquid"
                } else {
                    "paint liquid"
                });
                self.dab(cx, &mut stroke, event.world);
                self.stroke = Some(stroke);
            }
            PointerPhase::Drag => {
                let Some(mut stroke) = self.stroke.take() else {
                    return;
                };
                let spacing = (self.size.radius * 0.25).max(0.1);
                let from = stroke.last;
                if event.world.distance(from) >= spacing {
                    for p in brush::along(from, event.world, spacing) {
                        self.dab(cx, &mut stroke, p);
                    }
                    stroke.last = event.world;
                }
                self.stroke = Some(stroke);
            }
            PointerPhase::Release => {
                if let Some(stroke) = self.stroke.take() {
                    cx.editor.commit_transaction();
                    cx.say(match stroke.work {
                        Work::Paint { .. } => cx.view().says(
                            "Painted liquid – Shift-drag erases",
                            "Painted liquid – hold the pen's button to erase",
                        ),
                        Work::Erase(_) => "Erased liquid",
                    });
                }
            }
            PointerPhase::Hover => {}
        }
    }

    fn overlay(&self, view: &ToolView) -> Vec<Shape> {
        vec![self.size.outline(view)]
    }

    fn panel(&self, view: &ToolView) -> Panel {
        Panel::new(vec![
            Widget::Caption("Liquid".into()),
            Widget::Menu {
                id: "mode".into(),
                options: vec!["Paint".into(), "Erase (any liquid)".into()],
                selected: usize::from(self.erase),
            },
            Widget::Menu {
                id: "kind".into(),
                options: NAMES.iter().map(|n| n.to_string()).collect(),
                selected: self.kind,
            },
            self.size.slider(view),
            Widget::Hint("Layer (painted and erased on):".into()),
            layer_menu::menu("layer", view.scene, self.layer.of(view.scene)),
            Widget::Hint(
                view.says(
                    "Shift-drag does the other mode.",
                    "Holding the pen's button does the other mode.",
                )
                .into(),
            ),
            Widget::Button {
                id: "remove".into(),
                label: "Remove all liquid on this level".into(),
                enabled: !view.scene.fluids.is_empty(),
            },
        ])
    }

    fn panel_event(&mut self, cx: &mut ToolContext, event: &PanelEvent) {
        match event {
            PanelEvent::Menu { id, index } if id == "mode" => {
                self.erase = *index == 1;
            }
            PanelEvent::Menu { id, index } if id == "kind" && *index < NAMES.len() => {
                // Choosing a liquid means painting it.
                self.kind = *index;
                self.erase = false;
            }
            PanelEvent::Menu { id, index } if id == "layer" => {
                let layer = layer_menu::picked(cx.scene(), *index);
                self.layer.choose(cx.scene(), layer);
            }
            PanelEvent::Button { id } if id == "remove" => {
                let message = match fluids::remove_all(cx.editor) {
                    Ok(true) => "Removed all liquid on this level".to_string(),
                    Ok(false) => "This level has no liquid".to_string(),
                    Err(e) => format!("Could not remove the liquid: {e}"),
                };
                cx.say(message);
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
        s.insert("erase".into(), self.erase.to_string());
        s
    }

    fn restore(&mut self, settings: &ToolSettings) {
        self.size.restore(settings);
        if let Some(i) = brush::option(&NAMES, settings, "kind") {
            self.kind = i;
        }
        self.erase = settings.get("erase").is_some_and(|v| v == "true");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mapsloth_plugin_api::PointerKind;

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
        assert!(h.editor.undo().unwrap());
        assert!(!h.scene().fluids.is_empty(), "undo brings it back");
        // Drags that erased nothing left no empty undo steps behind.
        while h.editor.undo().unwrap() {}
        assert!(h.scene().fluids.is_empty(), "each drag was one step");
    }

    #[test]
    fn liquid_is_painted_and_erased_on_the_chosen_layer() {
        let mut h = Harness::new();
        let mut tool = LiquidTool::default();
        h.drag_from(&mut tool, (5.0, 5.0), (10.0, 5.0));
        // The menu: the ground, Objects, Floor.
        let layer = |index| PanelEvent::Menu {
            id: "layer".into(),
            index,
        };
        h.panel_event(&mut tool, layer(1));
        h.drag_from(&mut tool, (5.0, 5.0), (10.0, 5.0));
        let on: Vec<_> = h.scene().fluids.iter().map(|f| f.layer).collect();
        assert_eq!(on, [None, Some(LayerId(1))], "two waters, not one");
        h.modifiers.shift = true;
        for _ in 0..3 {
            h.drag_from(&mut tool, (4.0, 5.0), (11.0, 5.0));
        }
        let on: Vec<_> = h.scene().fluids.iter().map(|f| f.layer).collect();
        assert_eq!(on, [None], "the ground's stays");
    }

    #[test]
    fn a_pen_s_eraser_end_erases_liquid() {
        let mut h = Harness::new();
        let mut tool = LiquidTool::default();
        h.drag_from(&mut tool, (5.0, 5.0), (10.0, 5.0));
        assert!(!h.scene().fluids.is_empty());
        h.kind = PointerKind::Eraser;
        for _ in 0..3 {
            h.drag_from(&mut tool, (4.0, 5.0), (11.0, 5.0));
        }
        assert!(h.scene().fluids.is_empty(), "erased without Shift");
    }

    #[test]
    fn erase_mode_takes_any_liquid_and_the_button_clears_the_level() {
        let mut h = Harness::new();
        let mut tool = LiquidTool::default();
        // Lava on the left, water on the right.
        h.panel_event(
            &mut tool,
            PanelEvent::Menu {
                id: "kind".into(),
                index: 1,
            },
        );
        h.drag_from(&mut tool, (4.0, 5.0), (6.0, 5.0));
        h.panel_event(
            &mut tool,
            PanelEvent::Menu {
                id: "kind".into(),
                index: 0,
            },
        );
        h.drag_from(&mut tool, (10.0, 5.0), (12.0, 5.0));
        assert_eq!(h.scene().fluids.len(), 2);
        let painted = h.scene().clone();

        // Water is chosen, but the eraser takes the lava too.
        h.panel_event(
            &mut tool,
            PanelEvent::Menu {
                id: "mode".into(),
                index: 1,
            },
        );
        for _ in 0..3 {
            h.drag_from(&mut tool, (3.0, 5.0), (7.0, 5.0));
        }
        assert!(h.scene().fluids.iter().all(|f| f.kind == FluidKind::Water));
        assert_eq!(h.scene().fluids.len(), 1);

        h.panel_event(
            &mut tool,
            PanelEvent::Button {
                id: "remove".into(),
            },
        );
        assert!(h.scene().fluids.is_empty());
        assert!(h.editor.undo().unwrap());
        assert_eq!(h.scene().fluids.len(), 1, "one undo step");
        for _ in 0..3 {
            h.editor.undo().unwrap();
        }
        assert_eq!(h.scene(), &painted);
    }
}
