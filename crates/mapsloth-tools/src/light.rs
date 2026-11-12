//! The Light tool: click to place a light, drag lights to move them, edit
//! the selected light's radii and scale every light on the level.

use mapsloth_application::{lights, selection::Element};
use mapsloth_domain::{id::LightId, light::Light};
use mapsloth_plugin_api::{
    Click, Cursor, Handled, Panel, PanelEvent, PointerEvent, PointerPhase, Tool, ToolContext,
    ToolKey, ToolView, Widget,
};

use crate::{half_cell_point, unit};

/// How close (logical pixels) a press must be to a light to grab it.
pub const LIGHT_REACH: f64 = 10.0;

/// What the pointer is doing between press and release.
#[derive(Debug)]
enum Gesture {
    /// A press on empty space: places a light on release unless dragged.
    Place(Click),
    /// A press on a light: selects it; moves it once dragged (inside a
    /// "move light" transaction).
    Grab { id: LightId, click: Click },
}

/// Places, moves and edits lights.
#[derive(Debug, Default)]
pub struct LightTool {
    gesture: Option<Gesture>,
    /// The level's lights when the scale-all slider started moving (the
    /// whole drag is one undo step).
    scale_base: Option<Vec<Light>>,
    /// Position of the scale-all slider (2^value is the factor).
    scale: f64,
}

/// Formats a radius in grid cells in the grid's unit, without needless decimals.
fn length(cells: f64, cell_size: f64) -> String {
    let v = (cells * cell_size * 100.0).round() / 100.0;
    format!("{v}")
}

fn parse(text: &str) -> Option<f64> {
    text.trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.0)
}

impl LightTool {
    /// Sets the selected light's bright or dim radius from text in the grid's unit.
    fn set_radius(cx: &mut ToolContext, id: LightId, bright: bool, text: &str) {
        let Some(value) = parse(text) else {
            cx.say("Enter the radius as a number");
            return;
        };
        let cells = value / cx.scene().grid.cell_size.max(f64::EPSILON);
        let result = lights::edit_light(cx.editor, id, |l| {
            if bright {
                l.bright = cells.min(l.dim);
            } else {
                l.dim = cells;
                l.bright = l.bright.min(cells);
            }
        });
        cx.say(match result {
            Ok(()) => "Light radii changed".to_string(),
            Err(e) => format!("Could not change the light: {e}"),
        });
    }

    fn scale_all(&mut self, cx: &mut ToolContext, value: f64) {
        if self.scale_base.is_none() {
            cx.editor.begin_transaction("scale lights");
            self.scale_base = Some(cx.scene().level_lights().cloned().collect());
        }
        self.scale = value;
        let factor = 2f64.powf(value);
        let base = self.scale_base.clone().unwrap_or_default();
        let message = match lights::scale_lights_from(cx.editor, &base, factor) {
            Ok(0) => "There are no lights on this level".to_string(),
            Ok(n) => format!("Scaling {n} lights ×{factor:.2}"),
            Err(e) => format!("Could not scale the lights: {e}"),
        };
        cx.say(message);
    }

    fn finish_scaling(&mut self, cx: &mut ToolContext) {
        if self.scale_base.take().is_some() {
            cx.editor.commit_transaction();
        }
        self.scale = 0.0;
    }
}

impl Tool for LightTool {
    fn id(&self) -> &str {
        "mapsloth.light"
    }

    fn name(&self) -> &str {
        "Light"
    }

    fn shortcut(&self) -> Option<char> {
        Some('7')
    }

    fn hint(&self) -> &str {
        "Click to place a light, drag lights to move them (snapped to half cells, Ctrl: snapping on/off). [ and ] resize the selected light, O switches it on or off, the palette recolors it."
    }

    fn cursor(&self) -> Cursor {
        Cursor::Crosshair
    }

    fn inspects(&self, element: Element) -> bool {
        matches!(element, Element::Light(_))
    }

    fn deactivate(&mut self, cx: &mut ToolContext) {
        if let Some(Gesture::Grab { click, .. }) = self.gesture.take()
            && click.dragged()
        {
            cx.editor.commit_transaction();
        }
        self.finish_scaling(cx);
    }

    fn key(&mut self, cx: &mut ToolContext, key: ToolKey) -> Handled {
        let dragging =
            matches!(&self.gesture, Some(Gesture::Grab { click, .. }) if click.dragged());
        if key != ToolKey::Escape || !(dragging || self.scale_base.is_some()) {
            return Handled::No;
        }
        self.gesture = None;
        self.scale_base = None;
        self.scale = 0.0;
        let message = match cx.editor.rollback_transaction() {
            Ok(()) => "Cancelled".to_string(),
            Err(e) => format!("Could not cancel: {e}"),
        };
        cx.say(message);
        Handled::Yes
    }

    fn pointer(&mut self, cx: &mut ToolContext, event: &PointerEvent) {
        match event.phase {
            PointerPhase::Press => {
                let reach = cx.view().reach(LIGHT_REACH);
                let click = Click::press(event.screen);
                self.gesture = Some(match lights::light_at(cx.scene(), event.world, reach) {
                    Some(id) => {
                        cx.selection.clear();
                        cx.selection.set_light(Some(id));
                        cx.say("Light selected – drag it, [ ] resize, O switches, Delete removes");
                        Gesture::Grab { id, click }
                    }
                    None => Gesture::Place(click),
                });
            }
            PointerPhase::Drag => match &mut self.gesture {
                Some(Gesture::Place(click)) => {
                    click.moved(event.screen);
                }
                Some(Gesture::Grab { id, click }) => {
                    let was_dragged = click.dragged();
                    if !click.moved(event.screen) {
                        return;
                    }
                    if !was_dragged {
                        cx.editor.begin_transaction("move light");
                    }
                    let (id, to) = (
                        *id,
                        half_cell_point(&cx.view(), event.world, event.modifiers),
                    );
                    if cx.scene().light(id).is_some_and(|l| l.position != to)
                        && let Err(e) = lights::edit_light(cx.editor, id, |l| l.position = to)
                    {
                        cx.say(format!("Could not move the light: {e}"));
                    }
                }
                None => {}
            },
            PointerPhase::Release => match self.gesture.take() {
                Some(Gesture::Place(click)) if !click.dragged() => {
                    let at = half_cell_point(&cx.view(), event.world, event.modifiers);
                    let message = match lights::place_light(cx.editor, cx.ids, at, None) {
                        Ok(id) => {
                            cx.selection.clear();
                            cx.selection.set_light(Some(id));
                            "Light added – [ and ] resize it, O switches it, the palette recolors it"
                                .to_string()
                        }
                        Err(e) => format!("Could not add the light: {e}"),
                    };
                    cx.say(message);
                }
                Some(Gesture::Grab { click, .. }) if click.dragged() => {
                    cx.editor.commit_transaction();
                    cx.say("Light moved");
                }
                _ => {}
            },
            PointerPhase::Hover => {}
        }
    }

    fn panel(&self, view: &ToolView) -> Panel {
        let scene = view.scene;
        let mut widgets = Vec::new();
        if let Some(light) = view.selection.light().and_then(|id| scene.light(id)) {
            let cell = scene.grid.cell_size;
            widgets.extend([
                Widget::Caption(format!("Selected light ({}, Enter applies)", unit(scene))),
                Widget::TextField {
                    id: "bright".into(),
                    label: "Bright".into(),
                    value: length(light.bright, cell),
                    placeholder: String::new(),
                    multiline: false,
                },
                Widget::TextField {
                    id: "dim".into(),
                    label: "Dim".into(),
                    value: length(light.dim, cell),
                    placeholder: String::new(),
                    multiline: false,
                },
            ]);
        }
        widgets.push(Widget::Slider {
            id: "scale".into(),
            label: format!(
                "Scale all lights on this level: ×{}",
                (2f64.powf(self.scale) * 100.0).round() / 100.0
            ),
            min: -2.0,
            max: 2.0,
            value: self.scale,
        });
        Panel { widgets }
    }

    fn panel_event(&mut self, cx: &mut ToolContext, event: &PanelEvent) {
        match event {
            PanelEvent::TextDone { id, text } => {
                if let Some(light) = cx.selection.light() {
                    Self::set_radius(cx, light, id == "bright", text);
                }
            }
            PanelEvent::Slider { id, value } if id == "scale" => self.scale_all(cx, *value),
            PanelEvent::SliderDone { id } if id == "scale" => self.finish_scaling(cx),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use mapsloth_domain::{geometry::Point, scene::Scene};

    use super::*;
    use crate::testing::Harness;

    /// The level's only light and its position.
    fn only_light(scene: &Scene) -> Option<(LightId, Point)> {
        let mut lights = scene.level_lights();
        let l = lights.next()?;
        lights.next().is_none().then_some((l.id, l.position))
    }

    #[test]
    fn a_click_places_a_light_on_half_cells_and_selects_it() {
        let mut h = Harness::new();
        let mut tool = LightTool::default();
        h.click(&mut tool, 3.3, 4.8);
        let (id, at) = only_light(h.scene()).unwrap();
        assert_eq!(at, Point::new(3.5, 5.0));
        assert_eq!(h.selection.light(), Some(id));
        assert!(h.editor.undo().unwrap());
        assert!(only_light(h.scene()).is_none());
    }

    #[test]
    fn dragging_a_light_moves_it_in_one_undo_step() {
        let mut h = Harness::new();
        let mut tool = LightTool::default();
        h.click(&mut tool, 3.0, 3.0);
        h.drag_from(&mut tool, (3.0, 3.0), (6.2, 7.0));
        let (_, at) = only_light(h.scene()).unwrap();
        assert_eq!(at, Point::new(6.0, 7.0));
        assert!(h.editor.undo().unwrap());
        assert_eq!(only_light(h.scene()).unwrap().1, Point::new(3.0, 3.0));
    }

    #[test]
    fn escape_while_dragging_puts_the_light_back() {
        let mut h = Harness::new();
        let mut tool = LightTool::default();
        h.click(&mut tool, 3.0, 3.0);
        let (a, b) = (h.at(3.0, 3.0), h.at(8.0, 8.0));
        h.press(&mut tool, a);
        h.drag(&mut tool, b);
        assert_eq!(tool.key(&mut h.cx(), ToolKey::Escape), Handled::Yes);
        h.release(&mut tool, b);
        assert_eq!(only_light(h.scene()).unwrap().1, Point::new(3.0, 3.0));
        assert_eq!(
            tool.key(&mut h.cx(), ToolKey::Escape),
            Handled::No,
            "nothing to cancel"
        );
    }

    #[test]
    fn the_panel_edits_the_selected_lights_radii_in_feet() {
        let mut h = Harness::new();
        let mut tool = LightTool::default();
        h.click(&mut tool, 3.0, 3.0);
        h.panel_event(
            &mut tool,
            PanelEvent::TextDone {
                id: "dim".into(),
                text: "40".into(),
            },
        );
        let id = h.selection.light().unwrap();
        assert_eq!(h.scene().light(id).unwrap().dim, 8.0, "40 ft = 8 cells");
        let panel = h.panel(&tool);
        assert!(panel.widgets.contains(&Widget::TextField {
            id: "dim".into(),
            label: "Dim".into(),
            value: "40".into(),
            placeholder: String::new(),
            multiline: false,
        }));
    }

    #[test]
    fn scaling_all_lights_is_one_undo_step() {
        let mut h = Harness::new();
        let mut tool = LightTool::default();
        h.click(&mut tool, 3.0, 3.0);
        let id = h.selection.light().unwrap();
        let dim = h.scene().light(id).unwrap().dim;
        for value in [0.5, 1.0] {
            h.panel_event(
                &mut tool,
                PanelEvent::Slider {
                    id: "scale".into(),
                    value,
                },
            );
        }
        h.panel_event(&mut tool, PanelEvent::SliderDone { id: "scale".into() });
        assert_eq!(h.scene().light(id).unwrap().dim, dim * 2.0);
        assert!(h.editor.undo().unwrap());
        assert_eq!(h.scene().light(id).unwrap().dim, dim);
    }
}
