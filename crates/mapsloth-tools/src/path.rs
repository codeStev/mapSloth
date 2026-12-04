//! The Path tool: draw a road or trail point by point or as a freehand
//! stroke with the texture in the tool's slot (ADR-0030, ADR-0068); the
//! selected path's texture and width can be changed below the settings for
//! new paths.

use mapsloth_application::{limits, paths, selection::Element, snap};
use mapsloth_domain::{geometry::Point, scene::ContentHash};
use mapsloth_plugin_api::{
    AssetItem, Click, Cursor, Drops, Handled, Modifiers, Panel, PanelEvent, PointerEvent,
    PointerPhase, Shape, Style, Tool, ToolContext, ToolKey, ToolSettings, ToolView, Widget,
};

use crate::{brush, unit};

/// Widths of the former width menu, in grid cells (older settings).
const OLD_WIDTHS: [f64; 6] = [0.5, 1.0, 1.5, 2.0, 3.0, 4.0];
/// Range of the width slider, in grid cells.
const WIDTH: (f64, f64) = (0.25, 6.0);
/// The widest path that may be typed, in grid cells.
const WIDTH_LIMIT: f64 = limits::MAX_PATH_WIDTH;
/// How close (logical pixels) a click must be to the last point to finish.
const REACH: f64 = 10.0;
/// A freehand stroke records the pointer every this many grid units.
const STROKE_SPACING: f64 = 0.05;

/// Draws paths.
#[derive(Debug)]
pub struct PathTool {
    /// Points drawn so far.
    draft: Vec<Point>,
    /// The texture in the slot (the picked asset while empty).
    texture: Option<ContentHash>,
    /// Width of new paths in grid cells.
    width: f64,
    /// The width slider is moving the selected path (an open transaction).
    widening: bool,
    click: Option<Click>,
    /// Where the pointer went since the press (a freehand stroke once dragged).
    stroke: Vec<Point>,
    cursor: Option<Point>,
}

impl Default for PathTool {
    fn default() -> Self {
        Self {
            draft: Vec::new(),
            texture: None,
            width: 1.5,
            widening: false,
            click: None,
            stroke: Vec::new(),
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
        let width = self.width;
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
            if q.distance(event.screen) <= REACH {
                self.finish(cx);
                return;
            }
        }
        self.draft
            .push(point(&cx.view(), event.world, event.modifiers));
        let n = self.draft.len();
        cx.say(format!(
            "{n} points – click the last point again or press Enter to finish, Backspace takes a point back, Esc cancels"
        ));
    }

    /// A freehand stroke ended: its shape in a few points becomes the path,
    /// or continues the points clicked so far.
    fn stroke_done(&mut self, cx: &mut ToolContext) {
        let stroke = std::mem::take(&mut self.stroke);
        let mut points = paths::simplify(&stroke, paths::STROKE_TOLERANCE);
        if self.draft.is_empty() {
            self.draft = points;
            self.finish(cx);
            return;
        }
        if let (Some(last), Some(first)) = (self.draft.last(), points.first())
            && last.distance(*first) < STROKE_SPACING
        {
            points.remove(0);
        }
        self.draft.extend(points);
        cx.say(format!(
            "{} points – go on clicking or drawing; click the last point again or press Enter to finish",
            self.draft.len()
        ));
    }

    fn set_texture(&mut self, cx: &mut ToolContext, asset: ContentHash) {
        self.texture = Some(asset);
        cx.say("New paths use this texture – click points or draw on the map");
    }

    fn set_selected_texture(cx: &mut ToolContext, asset: ContentHash) {
        let Some(id) = cx.selection.path() else {
            return;
        };
        let result = paths::edit_path(cx.editor, id, |p| p.texture = asset);
        cx.say(match result {
            Ok(()) => "The selected path uses this texture".to_string(),
            Err(e) => format!("Could not change the path: {e}"),
        });
    }

    /// The selected path's width moved (one undo step per drag).
    fn set_selected_width(&mut self, cx: &mut ToolContext, value: f64) {
        let Some(id) = cx.selection.path() else {
            return;
        };
        if !self.widening {
            cx.editor.begin_transaction("change path width");
            self.widening = true;
        }
        let width = value.clamp(WIDTH.0, WIDTH_LIMIT);
        if let Err(e) = paths::edit_path(cx.editor, id, |p| p.width = width) {
            cx.say(format!("Could not change the path: {e}"));
        }
    }

    fn finish_width(&mut self, cx: &mut ToolContext) {
        if std::mem::take(&mut self.widening) {
            cx.editor.commit_transaction();
        }
    }
}

/// The width widget for `width` cells.
fn width_widget(view: &ToolView, id: &str, width: f64) -> Widget {
    Widget::Number {
        id: id.into(),
        label: "Width".into(),
        min: WIDTH.0,
        max: WIDTH.1,
        limit: WIDTH_LIMIT,
        value: width,
        scale: view.scene.grid.cell_size,
        unit: format!("{} · {width:.2} cells", unit(view.scene)),
    }
}

/// The texture slot widget showing `texture`.
fn texture_slot(id: &str, texture: Option<ContentHash>) -> Widget {
    Widget::Assets {
        id: id.into(),
        items: vec![AssetItem {
            asset: texture,
            caption: "Texture".into(),
            empty: "Empty – drop or click a texture".into(),
            selected: false,
            color: None,
            adds: false,
        }],
        empty: String::new(),
        removable: false,
        drops: Drops::Items,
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
        Some('0')
    }

    fn group(&self) -> &str {
        "ground"
    }

    fn asset_category(&self) -> &str {
        "paths"
    }

    fn icon(&self) -> &str {
        "M4 21c2-6 6-6 8-9s2-6 8-9"
    }

    fn hint(&self) -> &str {
        "Click points of a road with the texture in the slot, or drag to draw it freehand; click the last point again or press Enter to finish, Backspace takes a point back, Esc cancels (Ctrl: snapping on/off for clicked points). In the Select tool, drag a selected path's points."
    }

    fn cursor(&self) -> Cursor {
        Cursor::Crosshair
    }

    fn inspects(&self, element: Element) -> bool {
        matches!(element, Element::Path(_))
    }

    fn deactivate(&mut self, cx: &mut ToolContext) {
        self.finish_width(cx);
        self.draft.clear();
        self.click = None;
        self.stroke.clear();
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
            ToolKey::Delete if !self.draft.is_empty() => {
                self.draft.pop();
                cx.say(match self.draft.len() {
                    0 => "Path cancelled".to_string(),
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
            PointerPhase::Press => {
                self.click = Some(Click::press(event.screen));
                self.stroke = vec![event.world];
            }
            PointerPhase::Drag => {
                if let Some(click) = &mut self.click {
                    click.moved(event.screen);
                    if self
                        .stroke
                        .last()
                        .is_none_or(|p| p.distance(event.world) >= STROKE_SPACING)
                    {
                        self.stroke.push(event.world);
                    }
                }
            }
            PointerPhase::Release => match self.click.take() {
                Some(click) if click.dragged() => {
                    self.stroke.push(event.world);
                    self.stroke_done(cx);
                }
                Some(_) => {
                    self.stroke.clear();
                    self.click(cx, event);
                }
                None => {}
            },
            PointerPhase::Hover => {}
        }
    }

    fn overlay(&self, view: &ToolView) -> Vec<Shape> {
        if self.click.as_ref().is_some_and(Click::dragged) {
            let mut line = self.draft.clone();
            line.extend(&self.stroke);
            return vec![Shape::Line {
                points: line,
                closed: false,
                style: Style::Draft,
            }];
        }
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
        let widgets = vec![
            Widget::Caption("New paths".into()),
            texture_slot("texture", self.texture.clone()),
            Widget::Hint("Click an asset while the Path tool is on, or drop one here.".into()),
            Widget::Button {
                id: "use".into(),
                label: "Use picked asset".into(),
                enabled: view.picked_asset.is_some(),
            },
            width_widget(view, "width", self.width),
        ];
        let mut panel = Panel::new(widgets);
        if let Some(path) = view.selection.path().and_then(|id| view.scene.path(id)) {
            panel.select([
                Widget::Caption("Selected path".into()),
                texture_slot("sel-texture", Some(path.texture.clone())),
                Widget::Button {
                    id: "sel-use".into(),
                    label: "Use picked asset".into(),
                    enabled: view.picked_asset.is_some(),
                },
                width_widget(view, "sel-width", path.width),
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
            PanelEvent::Slider { id, value } if id == "width" => {
                self.width = value.clamp(WIDTH.0, WIDTH_LIMIT);
            }
            PanelEvent::Slider { id, value } if id == "sel-width" => {
                self.set_selected_width(cx, *value);
            }
            PanelEvent::SliderDone { id } if id == "sel-width" => self.finish_width(cx),
            _ => {}
        }
    }

    fn asset_picked(&mut self, cx: &mut ToolContext, asset: &ContentHash) -> Handled {
        self.set_texture(cx, asset.clone());
        Handled::Yes
    }

    fn settings(&self) -> ToolSettings {
        [("width-value".to_string(), self.width.to_string())].into()
    }

    fn restore(&mut self, settings: &ToolSettings) {
        let value = settings
            .get("width-value")
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .or_else(|| brush::option(&OLD_WIDTHS, settings, "width").map(|i| OLD_WIDTHS[i]));
        if let Some(v) = value {
            self.width = v.clamp(WIDTH.0, WIDTH_LIMIT);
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
    fn a_freehand_stroke_becomes_a_path_through_few_points() {
        let mut h = Harness::new();
        let mut tool = PathTool::default();
        tool.asset_picked(&mut h.cx(), &road());
        // Right along y = 3, then down: an L drawn by hand.
        let mut trail: Vec<(f64, f64)> = (0..=40).map(|i| (2.0 + i as f64 * 0.2, 3.0)).collect();
        trail.extend((1..=20).map(|i| (10.0, 3.0 + i as f64 * 0.2)));
        let start = h.at(trail[0].0, trail[0].1);
        h.press(&mut tool, start);
        for &(x, y) in &trail[1..] {
            let p = h.at(x, y);
            h.drag(&mut tool, p);
        }
        assert!(
            matches!(tool.overlay(&h.view()).as_slice(), [Shape::Line { points, .. }] if points.len() > 20),
            "the stroke shows while drawing"
        );
        let end = h.at(10.0, 7.0);
        h.release(&mut tool, end);
        let path = h.scene().paths.first().expect("a path");
        assert!(path.points.len() <= 4, "{:?}", path.points);
        assert_eq!(path.points[0], Point::new(2.0, 3.0));
        assert_eq!(path.points.last(), Some(&Point::new(10.0, 7.0)));
        assert!(h.editor.undo().unwrap());
        assert!(h.scene().paths.is_empty(), "one undo step");
    }

    #[test]
    fn a_stroke_continues_clicked_points() {
        let mut h = Harness::new();
        let mut tool = PathTool::default();
        tool.asset_picked(&mut h.cx(), &road());
        h.click(&mut tool, 2.0, 2.0);
        h.drag_from(&mut tool, (6.0, 2.0), (6.0, 8.0));
        assert!(h.scene().paths.is_empty(), "still drawing");
        assert_eq!(tool.key(&mut h.cx(), ToolKey::Enter), Handled::Yes);
        assert_eq!(
            h.scene().paths[0].points,
            [
                Point::new(2.0, 2.0),
                Point::new(6.0, 2.0),
                Point::new(6.0, 8.0)
            ]
        );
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

    #[test]
    fn the_selected_paths_width_and_texture_change_apart_from_new_paths() {
        let mut h = Harness::new();
        let mut tool = PathTool::default();
        tool.asset_picked(&mut h.cx(), &road());
        for (x, y) in [(2.0, 2.0), (9.0, 2.0), (9.0, 2.0)] {
            h.click(&mut tool, x, y);
        }
        let id = h.selection.path().unwrap();
        for value in [2.0, 3.0] {
            h.panel_event(
                &mut tool,
                PanelEvent::Slider {
                    id: "sel-width".into(),
                    value,
                },
            );
        }
        h.panel_event(
            &mut tool,
            PanelEvent::SliderDone {
                id: "sel-width".into(),
            },
        );
        assert_eq!(h.scene().path(id).unwrap().width, 3.0);
        assert_eq!(tool.width, 1.5, "new paths unchanged");
        assert!(h.editor.undo().unwrap());
        assert_eq!(h.scene().path(id).unwrap().width, 1.5, "one undo step");
    }

    #[test]
    fn the_width_is_kept_and_the_old_menu_index_still_works() {
        let tool = PathTool {
            width: 2.5,
            ..PathTool::default()
        };
        let mut again = PathTool::default();
        again.restore(&tool.settings());
        assert_eq!(again.width, 2.5);
        again.restore(&[("width".to_string(), "4".to_string())].into());
        assert_eq!(again.width, 3.0);
    }
}
