//! The Path tool: draw a road or trail point by point with the texture in
//! the tool's slot (ADR-0030).

use mapsloth_application::{paths, selection::Element, snap};
use mapsloth_domain::{geometry::Point, scene::ContentHash};
use mapsloth_plugin_api::{
    AssetItem, Click, Cursor, Drops, Handled, Modifiers, Panel, PanelEvent, PointerEvent,
    PointerPhase, Shape, Style, Tool, ToolContext, ToolKey, ToolSettings, ToolView, Widget,
};

use crate::brush;

/// Widths in menu order, in grid cells.
const WIDTHS: [(f64, &str); 6] = [
    (0.5, "0.5 cells"),
    (1.0, "1 cell"),
    (1.5, "1.5 cells"),
    (2.0, "2 cells"),
    (3.0, "3 cells"),
    (4.0, "4 cells"),
];
/// How close (logical pixels) a click must be to the last point to finish.
const REACH: f64 = 10.0;

/// Draws paths.
#[derive(Debug)]
pub struct PathTool {
    /// Points drawn so far.
    draft: Vec<Point>,
    /// The texture in the slot (the picked asset while empty).
    texture: Option<ContentHash>,
    /// Index into [`WIDTHS`].
    width: usize,
    click: Option<Click>,
    cursor: Option<Point>,
}

impl Default for PathTool {
    fn default() -> Self {
        Self {
            draft: Vec::new(),
            texture: None,
            width: 2,
            click: None,
            cursor: None,
        }
    }
}

/// `world` snapped like polygon points (Ctrl: snapping on/off).
fn point(view: &ToolView, world: Point, modifiers: Modifiers) -> Point {
    snap::snap_point_on(view.scene.grid.kind, world, view.snap(modifiers).mode)
}

impl PathTool {
    /// Turns the points drawn so far into a path.
    fn finish(&mut self, cx: &mut ToolContext) {
        let points = std::mem::take(&mut self.draft);
        if points.len() < 2 {
            cx.say("A path needs at least two points");
            return;
        }
        let Some(texture) = self.texture.clone().or_else(|| cx.picked_asset.cloned()) else {
            cx.say("Put a texture into the Path tool's slot first (click or drop an asset)");
            return;
        };
        let width = WIDTHS[self.width].0;
        let message = match paths::add_path(cx.editor, cx.ids, points, width, texture) {
            Ok(id) => {
                cx.selection.set_path(Some(id));
                "Path added".to_string()
            }
            Err(e) => format!("Could not add the path: {e}"),
        };
        cx.say(message);
    }

    /// A click: adds a point; the last point again finishes.
    fn click(&mut self, cx: &mut ToolContext, event: &PointerEvent) {
        if let Some(&last) = self.draft.last()
            && self.draft.len() >= 2
        {
            let q = cx.view().to_screen(last);
            if (q.x - event.screen.x).hypot(q.y - event.screen.y) <= REACH {
                self.finish(cx);
                return;
            }
        }
        self.draft
            .push(point(&cx.view(), event.world, event.modifiers));
        let n = self.draft.len();
        cx.say(format!(
            "{n} points – click the last point again or press Enter to finish, Esc to cancel"
        ));
    }

    fn set_texture(&mut self, cx: &mut ToolContext, asset: ContentHash) {
        self.texture = Some(asset);
        cx.say("Paths use this texture – click points on the map");
    }
}

impl Tool for PathTool {
    fn id(&self) -> &str {
        "mapsloth.path"
    }

    fn name(&self) -> &str {
        "Path"
    }

    fn shortcut(&self) -> Option<char> {
        Some('p')
    }

    fn hint(&self) -> &str {
        "Click points of a road with the picked asset as texture; click the last point again or press Enter to finish, Esc cancels (Ctrl: snapping on/off). In the Select tool, drag a selected path's points."
    }

    fn cursor(&self) -> Cursor {
        Cursor::Crosshair
    }

    fn keeps(&self, element: Element) -> bool {
        matches!(element, Element::Path(_))
    }

    fn deactivate(&mut self, _cx: &mut ToolContext) {
        self.draft.clear();
        self.click = None;
        self.cursor = None;
    }

    fn key(&mut self, cx: &mut ToolContext, key: ToolKey) -> Handled {
        match key {
            ToolKey::Enter if !self.draft.is_empty() => {
                self.finish(cx);
                Handled::Yes
            }
            ToolKey::Escape if !self.draft.is_empty() => {
                self.draft.clear();
                cx.say("Path cancelled");
                Handled::Yes
            }
            _ => Handled::No,
        }
    }

    fn pointer(&mut self, cx: &mut ToolContext, event: &PointerEvent) {
        self.cursor = Some(event.world);
        match event.phase {
            PointerPhase::Press => self.click = Some(Click::press(event.screen)),
            PointerPhase::Drag => {
                if let Some(click) = &mut self.click {
                    click.moved(event.screen);
                }
            }
            PointerPhase::Release => {
                if self.click.take().is_some_and(|c| !c.dragged()) {
                    self.click(cx, event);
                }
            }
            PointerPhase::Hover => {}
        }
    }

    fn overlay(&self, view: &ToolView) -> Vec<Shape> {
        if self.draft.is_empty() {
            return Vec::new();
        }
        let mut shapes = vec![
            Shape::Line {
                points: self.draft.clone(),
                closed: false,
                style: Style::Draft,
            },
            Shape::Dots {
                points: self.draft.clone(),
                style: Style::Draft,
            },
        ];
        if let (Some(last), Some(cursor)) = (self.draft.last(), self.cursor) {
            shapes.push(Shape::Line {
                points: vec![*last, point(view, cursor, Modifiers::default())],
                closed: false,
                style: Style::Next,
            });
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
                Widget::Hint("Click an asset while the Path tool is on, or drop one here.".into()),
                Widget::Button {
                    id: "use".into(),
                    label: "Use picked asset".into(),
                    enabled: view.picked_asset.is_some(),
                },
                Widget::Caption("Width".into()),
                Widget::Menu {
                    id: "width".into(),
                    options: WIDTHS.iter().map(|w| w.1.to_string()).collect(),
                    selected: self.width,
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
            PanelEvent::Menu { id, index } if id == "width" && *index < WIDTHS.len() => {
                self.width = *index;
            }
            _ => {}
        }
    }

    fn asset_picked(&mut self, cx: &mut ToolContext, asset: &ContentHash) -> Handled {
        self.set_texture(cx, asset.clone());
        Handled::Yes
    }

    fn settings(&self) -> ToolSettings {
        [("width".to_string(), self.width.to_string())].into()
    }

    fn restore(&mut self, settings: &ToolSettings) {
        if let Some(i) = brush::option(&WIDTHS, settings, "width") {
            self.width = i;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Harness;

    fn road() -> ContentHash {
        ContentHash::parse(&format!("sha256-{}", "e".repeat(64))).unwrap()
    }

    #[test]
    fn clicked_points_become_a_path_with_the_slots_texture() {
        let mut h = Harness::new();
        let mut tool = PathTool::default();
        h.panel_event(
            &mut tool,
            PanelEvent::Drop {
                id: "texture".into(),
                index: Some(0),
                asset: road(),
            },
        );
        h.click(&mut tool, 2.0, 2.0);
        h.click(&mut tool, 9.0, 2.0);
        h.click(&mut tool, 9.0, 2.0);
        let path = h.scene().paths.first().expect("a path");
        assert_eq!(path.texture, road());
        assert_eq!(path.points.len(), 2);
        assert_eq!(path.width, 1.5);
        assert_eq!(h.selection.path(), Some(path.id));
    }

    #[test]
    fn a_picked_asset_goes_into_the_slot() {
        let mut h = Harness::new();
        let mut tool = PathTool::default();
        assert_eq!(tool.asset_picked(&mut h.cx(), &road()), Handled::Yes);
        h.click(&mut tool, 2.0, 2.0);
        h.click(&mut tool, 5.0, 5.0);
        assert_eq!(tool.key(&mut h.cx(), ToolKey::Enter), Handled::Yes);
        assert_eq!(h.scene().paths[0].texture, road());
    }
}
