//! The Wall tool: draw walls point by point, snapping to the grid and to
//! other walls (new walls join the walls they touch); the panel sets what
//! new walls, or the selected wall, block and the wall texture they are
//! drawn with (ADR-0042; a slot like the Path tool's, empty = logical only).

use mapsloth_application::{
    selection::Element,
    walls::{self, WallLook, WallSnap},
};
use mapsloth_domain::{geometry::Point, scene::ContentHash, wall::Blocking};
use mapsloth_plugin_api::{
    AssetItem, Click, Cursor, Drops, Handled, Modifiers, Panel, PanelEvent, PointerEvent,
    PointerPhase, Shape, Style, Tool, ToolContext, ToolKey, ToolSettings, ToolView, Widget,
};

use crate::{brush, unit};

/// How close (logical pixels) points snap to walls and clicks hit them.
pub const WALL_REACH: f64 = 8.0;

/// Blocking presets in menu order.
const PRESETS: [(Blocking, &str); 4] = [
    (Blocking::WALL, "Wall"),
    (Blocking::TERRAIN, "Terrain wall"),
    (Blocking::INVISIBLE, "Invisible wall"),
    (Blocking::ETHEREAL, "Ethereal wall"),
];

/// Draws walls.
#[derive(Debug, Default)]
pub struct WallTool {
    /// Points drawn so far.
    draft: Vec<WallSnap>,
    /// What new walls block (index into [`PRESETS`]).
    preset: usize,
    click: Option<Click>,
    /// The cursor over the map and the modifiers held there.
    cursor: Option<(Point, Modifiers)>,
    /// The wall texture new walls are drawn with (`None`: logical only).
    texture: Option<ContentHash>,
    /// How thick new walls are drawn (`None`: as thick as the texture).
    thickness: Option<f64>,
    /// The thickness slider is moving a selected wall (an open transaction).
    thickening: bool,
}

/// Range of the Thickness slider, in grid cells.
const THICKNESS: (f64, f64) = (0.05, 1.5);

/// `world` snapped for walls (Ctrl: grid snapping off, walls still attract).
fn wall_point(view: &ToolView, world: Point, modifiers: Modifiers) -> WallSnap {
    let mode = view.snap(modifiers).mode;
    walls::snap_wall_point(view.scene, world, view.reach(WALL_REACH), mode, &[])
}

impl WallTool {
    /// Turns the points drawn so far into a wall.
    fn finish(&mut self, cx: &mut ToolContext) {
        let points = std::mem::take(&mut self.draft);
        if points.len() < 2 {
            cx.say("A wall needs at least two points");
            return;
        }
        let blocks = PRESETS[self.preset].0;
        let look = WallLook {
            style: self.texture.clone(),
            thickness: self.thickness,
        };
        let message = match walls::add_styled_wall(cx.editor, cx.ids, &points, blocks, look) {
            Ok(id) => {
                cx.selection.set_wall(Some(id));
                "Wall added – keep clicking for the next one".to_string()
            }
            Err(e) => format!("Could not add the wall: {e}"),
        };
        cx.say(message);
    }

    /// Puts `texture` into the slot; with a wall selected, draws it with it.
    fn set_texture(&mut self, cx: &mut ToolContext, texture: Option<ContentHash>) {
        if let Some(wall) = cx.selection.wall() {
            let result = walls::set_style(cx.editor, wall, texture.clone());
            cx.say(match (result, texture.is_some()) {
                (Ok(()), true) => "The selected wall is drawn with this texture".to_string(),
                (Ok(()), false) => "The selected wall is logical only (not drawn)".to_string(),
                (Err(e), _) => format!("Could not change the wall: {e}"),
            });
        } else {
            cx.say(if texture.is_some() {
                "New walls are drawn with this texture"
            } else {
                "New walls are logical only (not drawn)"
            });
        }
        self.texture = texture;
    }

    /// The Thickness slider moved: the selected wall (one undo step per
    /// drag) or new walls.
    fn set_thickness(&mut self, cx: &mut ToolContext, value: f64) {
        let value = value.clamp(THICKNESS.0, THICKNESS.1);
        match cx.selection.wall() {
            Some(wall) => {
                if !self.thickening {
                    cx.editor.begin_transaction("change wall thickness");
                    self.thickening = true;
                }
                if let Err(e) = walls::set_thickness(cx.editor, wall, Some(value)) {
                    cx.say(format!("Could not change the wall: {e}"));
                }
            }
            None => self.thickness = Some(value),
        }
    }

    /// Ends a thickness drag on the selected wall.
    fn finish_thickness(&mut self, cx: &mut ToolContext) {
        if std::mem::take(&mut self.thickening) {
            cx.editor.commit_transaction();
        }
    }

    /// A click: adds a point; the last point again finishes the wall, the
    /// first point closes it into a loop.
    fn click(&mut self, cx: &mut ToolContext, event: &PointerEvent) {
        let view = cx.view();
        let near = |p: Point| {
            let q = view.to_screen(p);
            (q.x - event.screen.x).hypot(q.y - event.screen.y) <= WALL_REACH
        };
        let long = self.draft.len() >= 2;
        if long && self.draft.last().is_some_and(|w| near(w.point())) {
            self.finish(cx);
            return;
        }
        if let Some(first) = self.draft.first().copied()
            && long
            && near(first.point())
        {
            self.draft.push(WallSnap::Vertex(first.point()));
            self.finish(cx);
            return;
        }
        self.draft
            .push(wall_point(&view, event.world, event.modifiers));
        let n = self.draft.len();
        cx.say(format!(
            "{n} points – click the last point again or press Enter to finish, Esc to cancel"
        ));
    }
}

impl Tool for WallTool {
    fn id(&self) -> &str {
        "mapsloth.wall"
    }

    fn name(&self) -> &str {
        "Wall"
    }

    fn shortcut(&self) -> Option<char> {
        Some('5')
    }

    fn hint(&self) -> &str {
        "Click wall points; click the last point again or press Enter to finish, the first point to close a room, Esc cancels. Points snap to the grid and to other walls (Ctrl: grid snapping off, walls still attract); walls join the walls they touch. Click a wall texture to draw walls with it."
    }

    fn cursor(&self) -> Cursor {
        Cursor::Crosshair
    }

    fn inspects(&self, element: Element) -> bool {
        matches!(element, Element::Wall(_))
    }

    fn deactivate(&mut self, cx: &mut ToolContext) {
        self.finish_thickness(cx);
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
                cx.say("Wall cancelled");
                Handled::Yes
            }
            _ => Handled::No,
        }
    }

    fn pointer(&mut self, cx: &mut ToolContext, event: &PointerEvent) {
        self.cursor = Some((event.world, event.modifiers));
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
        let points: Vec<Point> = self.draft.iter().map(|w| w.point()).collect();
        let mut shapes = vec![
            Shape::Line {
                points: points.clone(),
                closed: false,
                style: Style::Draft,
            },
            Shape::Dots {
                points: points.clone(),
                style: Style::Draft,
            },
        ];
        if let (Some(last), Some((cursor, modifiers))) = (points.last(), self.cursor) {
            shapes.push(Shape::Line {
                points: vec![*last, wall_point(view, cursor, modifiers).point()],
                closed: false,
                style: Style::Next,
            });
        }
        shapes
    }

    fn panel(&self, view: &ToolView) -> Panel {
        let selected = view.selection.wall().and_then(|id| view.scene.wall(id));
        let index = selected
            .and_then(|w| PRESETS.iter().position(|p| p.0 == w.blocks))
            .unwrap_or(self.preset);
        let (blocks, texture) = if selected.is_some() {
            ("Selected wall blocks", "Selected wall's texture")
        } else {
            ("New walls block", "Wall texture")
        };
        let shown = selected.map_or(self.texture.clone(), |w| w.style.clone());
        // The thickness shown: the wall's (or new walls') own, else the
        // texture's height.
        let own = selected.map_or(self.thickness, |w| w.thickness);
        let texture_height = shown.as_ref().map(|t| view.assets.base_size(t).y);
        let thickness = own.or(texture_height).unwrap_or(0.25);
        let real = thickness * view.scene.grid.cell_size;
        let label = format!(
            "Thickness: {:.2} cells ({real:.1} {}){}",
            thickness,
            unit(view.scene),
            if own.is_none() {
                " – the texture's"
            } else {
                ""
            }
        );
        Panel {
            widgets: vec![
                Widget::Caption(blocks.into()),
                Widget::Menu {
                    id: "blocks".into(),
                    options: PRESETS.iter().map(|p| p.1.to_string()).collect(),
                    selected: index,
                },
                Widget::Caption(texture.into()),
                Widget::Assets {
                    id: "texture".into(),
                    items: vec![AssetItem {
                        asset: shown.clone(),
                        caption: String::new(),
                        empty: "None – logical walls only".into(),
                        selected: false,
                        color: None,
                    }],
                    empty: String::new(),
                    removable: false,
                    drops: Drops::Items,
                },
                Widget::Hint(
                    "Click a wall texture (category \"walls\") while the Wall tool is on, or drop one here; walls are then drawn with it, as thick as it is high."
                        .into(),
                ),
                Widget::Button {
                    id: "use".into(),
                    label: "Use picked asset".into(),
                    enabled: view.picked_asset.is_some(),
                },
                Widget::Button {
                    id: "none".into(),
                    label: "No texture (logical only)".into(),
                    enabled: shown.is_some(),
                },
                Widget::Slider {
                    id: "thickness".into(),
                    label,
                    min: THICKNESS.0,
                    max: THICKNESS.1,
                    value: thickness.clamp(THICKNESS.0, THICKNESS.1),
                },
                Widget::Button {
                    id: "texture-thickness".into(),
                    label: "As thick as the texture".into(),
                    enabled: own.is_some(),
                },
            ],
        }
    }

    fn panel_event(&mut self, cx: &mut ToolContext, event: &PanelEvent) {
        match event {
            PanelEvent::Menu { id, index } if id == "blocks" => {
                let Some(&(blocks, _)) = PRESETS.get(*index) else {
                    return;
                };
                match cx.selection.wall() {
                    Some(wall) => {
                        let result = walls::set_blocking(cx.editor, wall, blocks);
                        cx.say(match result {
                            Ok(()) => "Wall changed".to_string(),
                            Err(e) => format!("Could not change the wall: {e}"),
                        });
                    }
                    None => self.preset = *index,
                }
            }
            PanelEvent::Drop { id, asset, .. } if id == "texture" => {
                self.set_texture(cx, Some(asset.clone()));
            }
            PanelEvent::Button { id } if id == "use" => match cx.picked_asset.cloned() {
                Some(asset) => self.set_texture(cx, Some(asset)),
                None => cx.say("Pick a wall texture in the Assets panel first"),
            },
            PanelEvent::Button { id } if id == "none" => self.set_texture(cx, None),
            PanelEvent::Slider { id, value } if id == "thickness" => {
                self.set_thickness(cx, *value);
            }
            PanelEvent::SliderDone { id } if id == "thickness" => self.finish_thickness(cx),
            PanelEvent::Button { id } if id == "texture-thickness" => match cx.selection.wall() {
                Some(wall) => {
                    if let Err(e) = walls::set_thickness(cx.editor, wall, None) {
                        cx.say(format!("Could not change the wall: {e}"));
                    }
                }
                None => self.thickness = None,
            },
            _ => {}
        }
    }

    fn asset_picked(&mut self, cx: &mut ToolContext, asset: &ContentHash) -> Handled {
        self.set_texture(cx, Some(asset.clone()));
        Handled::Yes
    }

    fn settings(&self) -> ToolSettings {
        let mut settings: ToolSettings = [("blocks".to_string(), self.preset.to_string())].into();
        if let Some(texture) = &self.texture {
            settings.insert("texture".into(), texture.as_str().into());
        }
        if let Some(t) = self.thickness {
            settings.insert("thickness".into(), t.to_string());
        }
        settings
    }

    fn restore(&mut self, settings: &ToolSettings) {
        if let Some(i) = brush::option(&PRESETS, settings, "blocks") {
            self.preset = i;
        }
        self.texture = settings.get("texture").and_then(|t| ContentHash::parse(t));
        self.thickness = settings
            .get("thickness")
            .and_then(|t| t.parse::<f64>().ok())
            .filter(|t| t.is_finite())
            .map(|t| t.clamp(THICKNESS.0, THICKNESS.1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Harness;

    fn stone() -> ContentHash {
        ContentHash::parse(&format!("sha256-{}", "5".repeat(64))).unwrap()
    }

    #[test]
    fn the_thickness_slider_sets_new_walls_and_the_selected_one() {
        let mut h = Harness::new();
        let mut tool = WallTool::default();
        tool.asset_picked(&mut h.cx(), &stone());
        let slide = |h: &mut Harness, tool: &mut WallTool, value| {
            h.panel_event(
                tool,
                PanelEvent::Slider {
                    id: "thickness".into(),
                    value,
                },
            );
            h.panel_event(
                tool,
                PanelEvent::SliderDone {
                    id: "thickness".into(),
                },
            );
        };
        slide(&mut h, &mut tool, 0.3);
        for (x, y) in [(2.0, 2.0), (8.0, 2.0), (8.0, 2.0)] {
            h.click(&mut tool, x, y);
        }
        let wall = h.scene().level_walls().next().expect("a wall").clone();
        assert_eq!(wall.thickness, Some(0.3), "new walls take it");

        // With the wall selected, a drag changes it in one undo step.
        h.selection.set_wall(Some(wall.id));
        h.panel_event(
            &mut tool,
            PanelEvent::Slider {
                id: "thickness".into(),
                value: 0.5,
            },
        );
        slide(&mut h, &mut tool, 0.8);
        assert_eq!(h.scene().wall(wall.id).unwrap().thickness, Some(0.8));
        assert!(h.editor.undo().unwrap());
        assert_eq!(h.scene().wall(wall.id).unwrap().thickness, Some(0.3));
        h.panel_event(
            &mut tool,
            PanelEvent::Button {
                id: "texture-thickness".into(),
            },
        );
        assert_eq!(h.scene().wall(wall.id).unwrap().thickness, None);
    }

    #[test]
    fn walls_are_drawn_with_the_texture_in_the_slot() {
        let mut h = Harness::new();
        let mut tool = WallTool::default();
        assert_eq!(tool.asset_picked(&mut h.cx(), &stone()), Handled::Yes);
        for (x, y) in [(2.0, 2.0), (8.0, 2.0), (8.0, 2.0)] {
            h.click(&mut tool, x, y);
        }
        let wall = h.scene().level_walls().next().expect("a wall").clone();
        assert_eq!(wall.style, Some(stone()));
        // With the wall selected, the slot changes it.
        h.selection.set_wall(Some(wall.id));
        tool.panel_event(&mut h.cx(), &PanelEvent::Button { id: "none".into() });
        assert_eq!(h.scene().wall(wall.id).unwrap().style, None, "logical only");
        assert_eq!(tool.texture, None);
        tool.asset_picked(&mut h.cx(), &stone());
        assert_eq!(h.scene().wall(wall.id).unwrap().style, Some(stone()));
        let mut again = WallTool::default();
        again.restore(&tool.settings());
        assert_eq!(again.texture, Some(stone()), "remembered");
    }

    #[test]
    fn clicking_the_last_point_again_finishes_the_wall() {
        let mut h = Harness::new();
        let mut tool = WallTool::default();
        h.click(&mut tool, 2.0, 2.0);
        h.click(&mut tool, 8.0, 2.0);
        assert_eq!(h.overlay(&tool).len(), 3);
        h.click(&mut tool, 8.0, 2.0);
        let wall = h.scene().level_walls().next().expect("a wall");
        assert_eq!(
            wall.points,
            vec![Point::new(2.0, 2.0), Point::new(8.0, 2.0)]
        );
        assert_eq!(h.selection.wall(), Some(wall.id));
    }

    #[test]
    fn clicking_the_first_point_closes_a_room() {
        let mut h = Harness::new();
        let mut tool = WallTool::default();
        for (x, y) in [(2.0, 2.0), (8.0, 2.0), (8.0, 6.0), (2.0, 2.0)] {
            h.click(&mut tool, x, y);
        }
        let wall = h.scene().level_walls().next().expect("a wall");
        assert_eq!(wall.points.first(), wall.points.last(), "a loop");
    }

    #[test]
    fn the_menu_sets_new_walls_or_changes_the_selected_one() {
        let mut h = Harness::new();
        let mut tool = WallTool::default();
        let menu = |index| PanelEvent::Menu {
            id: "blocks".into(),
            index,
        };
        h.panel_event(&mut tool, menu(1));
        h.click(&mut tool, 2.0, 2.0);
        h.click(&mut tool, 6.0, 2.0);
        assert_eq!(tool.key(&mut h.cx(), ToolKey::Enter), Handled::Yes);
        let id = h.selection.wall().unwrap();
        assert_eq!(h.scene().wall(id).unwrap().blocks, Blocking::TERRAIN);
        h.panel_event(&mut tool, menu(2));
        assert_eq!(h.scene().wall(id).unwrap().blocks, Blocking::INVISIBLE);
        assert_eq!(tool.preset, 1, "new walls unchanged");
    }
}
