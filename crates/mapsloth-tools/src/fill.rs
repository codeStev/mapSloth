//! The Fill tool: cover rectangles, polygons or the whole map with the
//! texture in its slot as a repeating floor (ADR-0026). The slot works
//! like the Path tool's: click an asset while the tool is on, or drop one.
//! New fills go on the first Floor layer unless the panel's Layer menu
//! picks another (objects go on the Layers list's target layer instead);
//! the selected fill's texture and layer can be changed below.

use mapsloth_application::{
    fills::{self, FillLook},
    layers,
    selection::Element,
    snap,
};
use mapsloth_domain::{
    fill::{Fill, rectangle},
    geometry::{Point, Rect},
    id::{LayerId, SceneId},
    scene::{ContentHash, Scene},
};
use mapsloth_plugin_api::{
    Click, Cursor, Handled, Modifiers, Panel, PanelEvent, PointerEvent, PointerPhase, Shape, Style,
    Tool, ToolContext, ToolKey, ToolView, Widget,
};

use crate::{no_texture_yet, same, slot};

/// How close (logical pixels) a click must be to the first point to close
/// the polygon.
const CLOSE_REACH: f64 = 8.0;

/// Covers areas with floor textures.
#[derive(Debug, Default)]
pub struct FillTool {
    /// Points of the polygon being drawn.
    draft: Vec<Point>,
    /// A press: a rectangle once dragged, else a polygon point.
    press: Option<(Click, Point)>,
    /// The rectangle being dragged (snapped corners).
    rect: Option<Rect>,
    /// The cursor over the map, for the line on to the next point.
    cursor: Option<Point>,
    /// The texture in the slot (the picked asset while empty).
    texture: Option<ContentHash>,
    /// The layer chosen for new fills and the map it was chosen in
    /// (`None`, another map or gone: the first Floor layer).
    layer: Option<(SceneId, LayerId)>,
    /// How far new fills turn their texture (degrees clockwise).
    rotation: f64,
    /// A slider of the selected fill is moving (one undo step per drag).
    adjusting: bool,
}

/// The layer new fills go on: `chosen` if it is one of this map's, else
/// the first Floor layer.
fn fill_layer(scene: &Scene, chosen: Option<(SceneId, LayerId)>) -> Option<LayerId> {
    chosen
        .filter(|(map, id)| *map == scene.id && scene.layer(*id).is_some())
        .map(|(_, id)| id)
        .or_else(|| layers::fill_layer(scene))
}

/// `world` snapped like scale handles (Ctrl: snapping on/off).
fn point(view: &ToolView, world: Point, modifiers: Modifiers) -> Point {
    snap::snap_point_on(view.scene.grid.kind, world, view.snap(modifiers).mode)
}

/// The widget turning a fill's texture.
fn rotation_widget(id: &str, degrees: f64) -> Widget {
    Widget::Number {
        id: id.into(),
        label: "Turn texture".into(),
        min: 0.0,
        max: 360.0,
        limit: 360.0,
        value: degrees,
        scale: 1.0,
        unit: "° clockwise".into(),
    }
}

/// Adds a fill like `tool`'s settings say (its layer: see [`fill_layer`];
/// grey textures meant to be tinted take the palette color).
fn create(cx: &mut ToolContext, tool: &FillTool, polygon: Vec<Point>) {
    let Some(texture) = tool.texture.clone().or_else(|| cx.picked_asset.cloned()) else {
        cx.say(cx.view().says(
            "Put a floor texture into the Fill tool's slot first (click or drop an asset)",
            "Put a floor texture into the Fill tool's slot first (tap an asset in the Library)",
        ));
        return;
    };
    let Some(layer) = fill_layer(cx.scene(), tool.layer) else {
        cx.say("The level has no layer");
        return;
    };
    let tint = cx.view().appearance(&texture).tint;
    let look = FillLook {
        texture,
        scale: 1.0,
        rotation: tool.rotation,
        tint,
    };
    let message = match fills::add_fill_on(cx.editor, cx.ids, layer, polygon, look) {
        Ok(id) => {
            cx.selection.set_fill(Some(id));
            "Fill added – change it under Selected fill, Delete removes it".to_string()
        }
        Err(e) => format!("Could not add the fill: {e}"),
    };
    cx.say(message);
}

/// The menu of the scene's layers, top first like the Layers list, showing `layer`.
fn layer_menu(id: &str, view: &ToolView, layer: Option<LayerId>) -> Widget {
    let layers = &view.scene.layers;
    let at = layer
        .and_then(|id| layers.iter().position(|l| l.id == id))
        .unwrap_or(0);
    Widget::Menu {
        id: id.into(),
        options: layers.iter().rev().map(|l| l.name.clone()).collect(),
        selected: layers.len().saturating_sub(at + 1),
    }
}

/// The layer at menu entry `index` of [`layer_menu`].
fn menu_layer(cx: &ToolContext, index: usize) -> Option<LayerId> {
    let layers = &cx.scene().layers;
    layers
        .len()
        .checked_sub(index + 1)
        .and_then(|i| layers.get(i))
        .map(|l| l.id)
}

impl FillTool {
    fn set_texture(&mut self, cx: &mut ToolContext, asset: ContentHash) {
        self.texture = Some(asset);
        cx.say(cx.view().says(
            "New fills use this texture – drag a rectangle or click polygon points",
            "New fills use this texture – drag a rectangle or tap polygon points",
        ));
    }

    /// Changes the selected fill's texture.
    fn set_selected_texture(cx: &mut ToolContext, asset: ContentHash) {
        let Some(id) = cx.selection.fill() else {
            return;
        };
        let result = fills::edit_fill(cx.editor, id, |f| f.texture = asset);
        cx.say(match result {
            Ok(()) => "The selected fill uses this texture".to_string(),
            Err(e) => format!("Could not change the fill: {e}"),
        });
    }

    /// A slider of the selected fill moved (one undo step per drag).
    fn adjust_selected(&mut self, cx: &mut ToolContext, change: impl FnOnce(&mut Fill)) {
        let Some(id) = cx.selection.fill() else {
            return;
        };
        if !self.adjusting {
            cx.editor.begin_transaction("change floor");
            self.adjusting = true;
        }
        if let Err(e) = fills::edit_fill(cx.editor, id, change) {
            cx.say(format!("Could not change the fill: {e}"));
        }
    }

    /// The slider was let go: the drag becomes one undo step.
    fn adjusted(&mut self, cx: &mut ToolContext) {
        if std::mem::take(&mut self.adjusting) {
            cx.editor.commit_transaction();
        }
    }

    /// Turns the polygon being drawn into a fill.
    fn finish(&mut self, cx: &mut ToolContext) {
        let polygon = std::mem::take(&mut self.draft);
        if polygon.len() < 3 {
            cx.say("A fill needs at least three points");
            return;
        }
        create(cx, self, polygon);
    }

    /// A click: adds a polygon point; the first point (closing it) or the
    /// last point again fills it.
    fn click(&mut self, cx: &mut ToolContext, event: &PointerEvent) {
        let view = cx.view();
        let next = point(&view, event.world, event.modifiers);
        // On the point as seen, or where snapping puts the click on it.
        let near = |p: &Point| {
            view.to_screen(*p).distance(event.screen) <= view.pixels(CLOSE_REACH) || same(*p, next)
        };
        if self.draft.len() >= 3
            && (self.draft.first().is_some_and(near) || self.draft.last().is_some_and(near))
        {
            self.finish(cx);
            return;
        }
        self.draft.push(next);
        let n = self.draft.len();
        cx.say(if cx.touch {
            format!("{n} points – tap the first or last point or Done to fill, Undo point takes a point back, Cancel stops")
        } else {
            format!("{n} points – click the first or last point or press Enter to fill, Backspace takes a point back, Esc cancels")
        });
    }
}

impl Tool for FillTool {
    fn drafting(&self) -> bool {
        !self.draft.is_empty()
    }

    fn id(&self) -> &str {
        "mapsloth.fill"
    }

    fn name(&self) -> &str {
        "Fill"
    }

    fn shortcut(&self) -> Option<char> {
        Some('7')
    }

    fn group(&self) -> &str {
        "ground"
    }

    fn asset_category(&self) -> &str {
        "patterns"
    }

    fn icon(&self) -> &str {
        "M3 3h18v18H3zM3 9l6-6M3 15L15 3M3 21L21 3M9 21l12-12M15 21l6-6"
    }

    fn hint(&self) -> &str {
        "Drag a rectangle, or click polygon points (Enter, the first or the last point again fills it; Backspace takes a point back, Esc cancels), to floor it with the texture in the slot. Ctrl: snapping on/off."
    }
    fn touch_hint(&self) -> &str {
        "Drag a rectangle, or tap polygon points (Done, the first or the last point again fills it; Undo point takes a point back, Cancel stops), to floor it with the texture in the slot."
    }

    fn cursor(&self) -> Cursor {
        Cursor::Crosshair
    }

    fn inspects(&self, element: Element) -> bool {
        matches!(element, Element::Fill(_))
    }

    fn leave(&mut self, cx: &mut ToolContext) {
        if self.draft.len() >= 3 {
            self.finish(cx);
        }
    }

    fn deactivate(&mut self, cx: &mut ToolContext) {
        self.adjusted(cx);
        self.draft.clear();
        self.press = None;
        self.rect = None;
        self.cursor = None;
    }

    fn key(&mut self, cx: &mut ToolContext, key: ToolKey) -> Handled {
        match key {
            ToolKey::Enter if !self.draft.is_empty() => {
                self.finish(cx);
                Handled::Yes
            }
            ToolKey::Escape if !self.draft.is_empty() || self.rect.is_some() => {
                self.draft.clear();
                self.press = None;
                self.rect = None;
                cx.say("Polygon cancelled");
                Handled::Yes
            }
            ToolKey::Delete if !self.draft.is_empty() => {
                self.draft.pop();
                cx.say(match self.draft.len() {
                    0 => "Polygon cancelled".to_string(),
                    n => format!("Took a point back – {n} left"),
                });
                Handled::Yes
            }
            _ => Handled::No,
        }
    }

    fn pointer(&mut self, cx: &mut ToolContext, event: &PointerEvent) {
        self.cursor = Some(event.world);
        match event.phase {
            PointerPhase::Press => self.press = Some((Click::press(event.screen), event.world)),
            PointerPhase::Drag => {
                if let Some((click, start)) = &mut self.press
                    && click.moved(event.screen)
                {
                    let view = cx.view();
                    let (a, b) = (
                        point(&view, *start, event.modifiers),
                        point(&view, event.world, event.modifiers),
                    );
                    self.rect = Some(Rect::spanning(a, b));
                }
            }
            PointerPhase::Release => {
                let Some((click, _)) = self.press.take() else {
                    return;
                };
                match self.rect.take() {
                    Some(rect) if click.dragged() => {
                        if rect.max.x - rect.min.x < 1e-6 || rect.max.y - rect.min.y < 1e-6 {
                            cx.say("The rectangle is empty – drag across at least one cell");
                        } else {
                            create(cx, self, rectangle(rect));
                        }
                    }
                    _ if !click.dragged() => self.click(cx, event),
                    _ => {}
                }
            }
            PointerPhase::Hover => {}
        }
    }

    fn overlay(&self, view: &ToolView) -> Vec<Shape> {
        let mut shapes = Vec::new();
        if let Some(rect) = self.rect {
            shapes.push(Shape::Rect {
                rect,
                style: Style::Draft,
            });
        }
        if !self.draft.is_empty() {
            shapes.push(Shape::Line {
                points: self.draft.clone(),
                closed: false,
                style: Style::Draft,
            });
            shapes.push(Shape::Dots {
                points: self.draft.clone(),
                style: Style::Draft,
            });
            if let (Some(last), Some(cursor)) = (self.draft.last(), self.cursor) {
                let next = point(view, cursor, Modifiers::default());
                shapes.push(Shape::Line {
                    points: vec![*last, next],
                    closed: false,
                    style: Style::Next,
                });
            }
        }
        shapes
    }

    fn panel(&self, view: &ToolView) -> Panel {
        let target = fill_layer(view.scene, self.layer);
        let widgets = vec![
            Widget::Caption("New fills".into()),
            slot(
                "texture",
                "Texture",
                self.texture.clone(),
                no_texture_yet(view),
            ),
            Widget::Hint(
                view.says(
                    "Click an asset while the Fill tool is on, or drop one here.",
                    "Tap an asset in the Library while the Fill tool is on.",
                )
                .into(),
            ),
            Widget::Button {
                id: "use".into(),
                label: "Use picked asset".into(),
                enabled: view.picked_asset.is_some(),
            },
            Widget::Hint("Layer (the first Floor layer unless you pick another):".into()),
            layer_menu("layer", view, target),
            rotation_widget("rotation", self.rotation),
            Widget::Button {
                id: "fill-map".into(),
                label: "Fill the whole map".into(),
                enabled: self.texture.is_some() || view.picked_asset.is_some(),
            },
        ];
        let mut panel = Panel::new(widgets);
        if let Some(fill) = view.selection.fill().and_then(|id| view.scene.fill(id)) {
            panel.select([
                Widget::Caption("Selected fill".into()),
                slot("sel-texture", "Texture", Some(fill.texture.clone()), ""),
                Widget::Button {
                    id: "sel-use".into(),
                    label: "Use picked asset".into(),
                    enabled: view.picked_asset.is_some(),
                },
                Widget::Hint("Its layer:".into()),
                layer_menu("sel-layer", view, Some(fill.layer)),
                rotation_widget("sel-rotation", fill.rotation.rem_euclid(360.0)),
                Widget::Slider {
                    id: "sel-shade".into(),
                    label: "Shade (darker, e.g. a roof side away from the sun)".into(),
                    min: 0.0,
                    max: 1.0,
                    value: fill.shade,
                },
            ]);
        }
        panel
    }

    fn panel_event(&mut self, cx: &mut ToolContext, event: &PanelEvent) {
        match event {
            PanelEvent::Drop { id, asset, .. } if id == "texture" => {
                self.set_texture(cx, asset.clone());
            }
            PanelEvent::Drop { id, asset, .. } if id == "sel-texture" => {
                Self::set_selected_texture(cx, asset.clone());
            }
            PanelEvent::Button { id } if id == "use" || id == "sel-use" => {
                match cx.picked_asset.cloned() {
                    Some(asset) if id == "use" => self.set_texture(cx, asset),
                    Some(asset) => Self::set_selected_texture(cx, asset),
                    None => cx.say("Pick an asset in the library first"),
                }
            }
            PanelEvent::Menu { id, index } if id == "layer" => {
                if let Some(layer) = menu_layer(cx, *index) {
                    self.layer = Some((cx.scene().id, layer));
                    cx.say("New fills go on this layer");
                }
            }
            PanelEvent::Menu { id, index } if id == "sel-layer" => {
                let (Some(layer), Some(fill)) = (menu_layer(cx, *index), cx.selection.fill())
                else {
                    return;
                };
                let result = layers::move_to_layer(cx.editor, &[], &[fill], &[], layer);
                cx.say(match result {
                    Ok(_) => "Moved the fill to that layer".to_string(),
                    Err(e) => format!("Could not move the fill: {e}"),
                });
            }
            PanelEvent::Slider { id, value } if id == "rotation" => {
                self.rotation = value.rem_euclid(360.0);
            }
            PanelEvent::Slider { id, value } if id == "sel-rotation" => {
                self.adjust_selected(cx, |f| f.rotation = value.rem_euclid(360.0));
            }
            PanelEvent::Slider { id, value } if id == "sel-shade" => {
                self.adjust_selected(cx, |f| f.shade = value.clamp(0.0, 1.0));
            }
            PanelEvent::SliderDone { id } if id == "sel-rotation" || id == "sel-shade" => {
                self.adjusted(cx);
            }
            PanelEvent::Button { id } if id == "fill-map" => {
                let size = cx.scene().size;
                create(cx, self, rectangle(Rect::spanning(Point::default(), size)));
            }
            _ => {}
        }
    }

    fn asset_picked(&mut self, cx: &mut ToolContext, asset: &ContentHash) -> Handled {
        self.set_texture(cx, asset.clone());
        Handled::Yes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Harness;

    fn floor() -> Option<ContentHash> {
        ContentHash::parse(&format!("sha256-{}", "f".repeat(64)))
    }

    #[test]
    fn dragging_a_rectangle_fills_it_snapped() {
        let mut h = Harness::new();
        let mut tool = FillTool::default();
        h.picked_asset = floor();
        h.drag_from(&mut tool, (1.2, 1.1), (4.8, 3.2));
        let fill = h.scene().fills.first().expect("a fill");
        assert!(fill.polygon.contains(&Point::new(1.0, 1.0)));
        assert!(fill.polygon.contains(&Point::new(5.0, 3.0)));
        assert_eq!(h.selection.fill(), Some(fill.id));
    }

    #[test]
    fn clicked_points_close_into_a_polygon_at_the_first_point() {
        let mut h = Harness::new();
        let mut tool = FillTool::default();
        h.picked_asset = floor();
        for (x, y) in [(2.0, 2.0), (8.0, 2.0), (5.0, 7.0)] {
            h.click(&mut tool, x, y);
        }
        assert!(h.scene().fills.is_empty());
        assert_eq!(h.overlay(&tool).len(), 3, "line, dots, next segment");
        h.click(&mut tool, 2.0, 2.0);
        assert_eq!(h.scene().fills[0].polygon.len(), 3);
        assert!(h.overlay(&tool).is_empty());
    }

    #[test]
    fn the_texture_slot_wins_over_the_picked_asset() {
        let mut h = Harness::new();
        let mut tool = FillTool::default();
        let stone = ContentHash::parse(&format!("sha256-{}", "e".repeat(64))).unwrap();
        tool.asset_picked(&mut h.cx(), &stone);
        h.picked_asset = floor();
        h.drag_from(&mut tool, (1.0, 1.0), (3.0, 3.0));
        assert_eq!(h.scene().fills[0].texture, stone);
    }

    #[test]
    fn textures_turn_for_new_and_selected_fills() {
        let mut h = Harness::new();
        let mut tool = FillTool {
            texture: floor(),
            ..FillTool::default()
        };
        let slide = |id: &str, value| PanelEvent::Slider {
            id: id.into(),
            value,
        };
        h.panel_event(&mut tool, slide("rotation", 30.0));
        h.drag_from(&mut tool, (1.0, 1.0), (4.0, 4.0));
        assert_eq!(h.scene().fills[0].rotation, 30.0);
        for value in [40.0, 90.0] {
            h.panel_event(&mut tool, slide("sel-rotation", value));
        }
        let done = |id: &str| PanelEvent::SliderDone { id: id.into() };
        h.panel_event(&mut tool, done("sel-rotation"));
        h.panel_event(&mut tool, slide("sel-shade", 0.4));
        h.panel_event(&mut tool, done("sel-shade"));
        let fill = &h.scene().fills[0];
        assert_eq!((fill.rotation, fill.shade), (90.0, 0.4));
        assert!(h.editor.undo().unwrap());
        assert!(h.editor.undo().unwrap());
        assert_eq!(h.scene().fills[0].rotation, 30.0, "a drag is one undo step");
    }

    #[test]
    fn the_same_click_again_closes_the_polygon_wherever_it_snapped() {
        let mut h = Harness::new();
        let mut tool = FillTool::default();
        h.picked_asset = floor();
        for (x, y) in [(2.2, 2.2), (8.0, 2.0), (8.0, 6.0), (2.2, 2.2)] {
            h.click(&mut tool, x, y);
        }
        assert_eq!(h.scene().fills[0].polygon.len(), 3);
    }

    #[test]
    fn fills_go_on_the_first_floor_layer_unless_the_menu_picks_another() {
        let mut h = Harness::new();
        let mut tool = FillTool::default();
        h.picked_asset = floor();
        // The harness targets Objects for objects; fills still go on Floor.
        h.drag_from(&mut tool, (1.0, 1.0), (3.0, 3.0));
        assert_eq!(h.scene().fills[0].layer, LayerId(2), "Floor");
        // The menu lists the top layer (Objects) first.
        h.panel_event(
            &mut tool,
            PanelEvent::Menu {
                id: "layer".into(),
                index: 0,
            },
        );
        h.drag_from(&mut tool, (5.0, 5.0), (7.0, 7.0));
        assert_eq!(h.scene().fills[1].layer, LayerId(1), "Objects");
    }

    #[test]
    fn the_selected_fill_changes_texture_and_layer() {
        let mut h = Harness::new();
        let mut tool = FillTool::default();
        h.picked_asset = floor();
        h.drag_from(&mut tool, (1.0, 1.0), (3.0, 3.0));
        let stone = ContentHash::parse(&format!("sha256-{}", "e".repeat(64))).unwrap();
        h.panel_event(
            &mut tool,
            PanelEvent::Drop {
                id: "sel-texture".into(),
                index: Some(0),
                asset: stone.clone(),
            },
        );
        h.panel_event(
            &mut tool,
            PanelEvent::Menu {
                id: "sel-layer".into(),
                index: 1,
            },
        );
        let fill = &h.scene().fills[0];
        assert_eq!((&fill.texture, fill.layer), (&stone, LayerId(2)));
        assert_eq!(tool.texture, None, "new fills unchanged");
    }

    #[test]
    fn backspace_takes_a_point_back_and_the_last_point_again_fills() {
        let mut h = Harness::new();
        let mut tool = FillTool::default();
        h.picked_asset = floor();
        for (x, y) in [(2.0, 2.0), (8.0, 2.0), (9.0, 9.0)] {
            h.click(&mut tool, x, y);
        }
        assert_eq!(tool.key(&mut h.cx(), ToolKey::Delete), Handled::Yes);
        h.click(&mut tool, 5.0, 7.0);
        h.click(&mut tool, 5.0, 7.0);
        let fill = &h.scene().fills[0];
        assert!(fill.polygon.contains(&Point::new(5.0, 7.0)));
        assert!(!fill.polygon.contains(&Point::new(9.0, 9.0)));
    }

    #[test]
    fn escape_drops_the_polygon_and_enter_finishes_it() {
        let mut h = Harness::new();
        let mut tool = FillTool::default();
        h.picked_asset = floor();
        h.click(&mut tool, 2.0, 2.0);
        assert_eq!(tool.key(&mut h.cx(), ToolKey::Escape), Handled::Yes);
        assert_eq!(tool.key(&mut h.cx(), ToolKey::Escape), Handled::No);
        for (x, y) in [(2.0, 2.0), (8.0, 2.0), (5.0, 7.0)] {
            h.click(&mut tool, x, y);
        }
        assert_eq!(tool.key(&mut h.cx(), ToolKey::Enter), Handled::Yes);
        assert_eq!(h.scene().fills.len(), 1);
    }
}
