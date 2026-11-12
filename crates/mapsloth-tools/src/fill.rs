//! The Fill tool: cover rectangles, polygons or the whole map with the
//! texture in its slot as a repeating floor (ADR-0026). The slot works
//! like the Path tool's: click an asset while the tool is on, or drop one.

use mapsloth_application::{fills, layers, snap};
use mapsloth_domain::{
    fill::rectangle,
    geometry::{Point, Rect},
    id::LayerId,
    scene::ContentHash,
};
use mapsloth_plugin_api::{
    AssetItem, Click, Cursor, Drops, Handled, Modifiers, Panel, PanelEvent, PointerEvent,
    PointerPhase, Shape, Style, Tool, ToolContext, ToolKey, ToolView, Widget,
};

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
    /// The layer new fills go on (`None` or gone: the first Floor layer).
    layer: Option<LayerId>,
}

/// `world` snapped like scale handles (Ctrl: snapping on/off).
fn point(view: &ToolView, world: Point, modifiers: Modifiers) -> Point {
    snap::snap_point_on(view.scene.grid.kind, world, view.snap(modifiers).mode)
}

/// Adds a fill with `texture` on `layer` (grey textures meant to be tinted
/// take the palette color).
fn create(
    cx: &mut ToolContext,
    texture: Option<ContentHash>,
    layer: Option<LayerId>,
    polygon: Vec<Point>,
) {
    let Some(texture) = texture.or_else(|| cx.picked_asset.cloned()) else {
        cx.say("Put a floor texture into the Fill tool's slot first (click or drop an asset)");
        return;
    };
    let scene = cx.scene();
    let Some(layer) = layer
        .filter(|id| scene.layer(*id).is_some())
        .or_else(|| layers::fill_layer(scene))
    else {
        cx.say("The level has no layer");
        return;
    };
    let tint = cx.view().appearance(&texture).tint;
    let message = match fills::add_fill_on(cx.editor, cx.ids, layer, texture, polygon, 1.0, tint) {
        Ok(id) => {
            cx.selection.set_fill(Some(id));
            "Fill added – Delete removes it".to_string()
        }
        Err(e) => format!("Could not add the fill: {e}"),
    };
    cx.say(message);
}

impl FillTool {
    /// The menu position of the layer new fills go on.
    fn layer_index(&self, view: &ToolView) -> usize {
        let layers = &view.scene.layers;
        let id = self
            .layer
            .filter(|id| view.scene.layer(*id).is_some())
            .or_else(|| layers::fill_layer(view.scene));
        let at = id
            .and_then(|id| layers.iter().position(|l| l.id == id))
            .unwrap_or(0);
        layers.len().saturating_sub(at + 1)
    }

    fn set_texture(&mut self, cx: &mut ToolContext, asset: ContentHash) {
        self.texture = Some(asset);
        cx.say("Fills use this texture – drag a rectangle or click polygon points");
    }

    /// Turns the polygon being drawn into a fill.
    fn finish(&mut self, cx: &mut ToolContext) {
        let polygon = std::mem::take(&mut self.draft);
        if polygon.len() < 3 {
            cx.say("A fill needs at least three points");
            return;
        }
        create(cx, self.texture.clone(), self.layer, polygon);
    }

    /// A click: adds a polygon point, or closes the polygon at the first point.
    fn click(&mut self, cx: &mut ToolContext, event: &PointerEvent) {
        if let Some(&first) = self.draft.first() {
            let q = cx.view().to_screen(first);
            let near = (q.x - event.screen.x).hypot(q.y - event.screen.y) <= CLOSE_REACH;
            if near && self.draft.len() >= 3 {
                self.finish(cx);
                return;
            }
        }
        self.draft
            .push(point(&cx.view(), event.world, event.modifiers));
        let n = self.draft.len();
        cx.say(format!(
            "{n} points – click the first point or press Enter to fill, Esc to cancel"
        ));
    }
}

impl Tool for FillTool {
    fn id(&self) -> &str {
        "mapsloth.fill"
    }

    fn name(&self) -> &str {
        "Fill"
    }

    fn shortcut(&self) -> Option<char> {
        Some('4')
    }

    fn hint(&self) -> &str {
        "Drag a rectangle, or click polygon points (Enter or the first point closes, Esc cancels), to floor it with the picked asset. Ctrl: snapping on/off."
    }

    fn cursor(&self) -> Cursor {
        Cursor::Crosshair
    }

    fn deactivate(&mut self, _cx: &mut ToolContext) {
        *self = Self::default();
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
                            create(cx, self.texture.clone(), self.layer, rectangle(rect));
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
        Panel {
            widgets: vec![
                Widget::Caption("Texture".into()),
                Widget::Assets {
                    id: "texture".into(),
                    items: vec![AssetItem {
                        asset: self.texture.clone(),
                        caption: String::new(),
                        empty: "Empty – drop or click a texture".into(),
                        selected: false,
                        color: None,
                    }],
                    empty: String::new(),
                    removable: false,
                    drops: Drops::Items,
                },
                Widget::Hint("Click an asset while the Fill tool is on, or drop one here.".into()),
                Widget::Button {
                    id: "use".into(),
                    label: "Use picked asset".into(),
                    enabled: view.picked_asset.is_some(),
                },
                Widget::Caption("Layer".into()),
                Widget::Menu {
                    id: "layer".into(),
                    options: view
                        .scene
                        .layers
                        .iter()
                        .rev()
                        .map(|l| l.name.clone())
                        .collect(),
                    selected: self.layer_index(view),
                },
                Widget::Button {
                    id: "fill-map".into(),
                    label: "Fill the whole map".into(),
                    enabled: self.texture.is_some() || view.picked_asset.is_some(),
                },
            ],
        }
    }

    fn panel_event(&mut self, cx: &mut ToolContext, event: &PanelEvent) {
        match event {
            PanelEvent::Drop { id, asset, .. } if id == "texture" => {
                self.set_texture(cx, asset.clone());
            }
            PanelEvent::Button { id } if id == "use" => match cx.picked_asset.cloned() {
                Some(asset) => self.set_texture(cx, asset),
                None => cx.say("Pick an asset in the Assets panel first"),
            },
            PanelEvent::Menu { id, index } if id == "layer" => {
                let layers = &cx.scene().layers;
                // The menu lists the layers top first, like the Layers panel.
                self.layer = layers
                    .len()
                    .checked_sub(index + 1)
                    .and_then(|i| layers.get(i))
                    .map(|l| l.id);
            }
            PanelEvent::Button { id } if id == "fill-map" => {
                let size = cx.scene().size;
                create(
                    cx,
                    self.texture.clone(),
                    self.layer,
                    rectangle(Rect::spanning(Point::default(), size)),
                );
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
    fn fills_go_on_the_layer_chosen_in_the_panel() {
        let mut h = Harness::new();
        let mut tool = FillTool::default();
        h.picked_asset = floor();
        // The harness has Floor (bottom) and Objects; the menu lists Objects first.
        tool.panel_event(
            &mut h.cx(),
            &PanelEvent::Menu {
                id: "layer".into(),
                index: 0,
            },
        );
        h.drag_from(&mut tool, (1.0, 1.0), (3.0, 3.0));
        assert_eq!(h.scene().fills[0].layer, LayerId(1), "Objects");
        assert_eq!(tool.layer_index(&h.view()), 0);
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
