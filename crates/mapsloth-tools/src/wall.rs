//! The Wall tool: draw walls point by point, snapping to the grid and to
//! other walls (new walls join the walls they touch); the panel sets what
//! new walls, or the selected wall, block.

use mapsloth_application::{
    selection::Element,
    walls::{self, WallSnap},
};
use mapsloth_domain::{geometry::Point, wall::Blocking};
use mapsloth_plugin_api::{
    Click, Cursor, Handled, Modifiers, Panel, PanelEvent, PointerEvent, PointerPhase, Shape, Style,
    Tool, ToolContext, ToolKey, ToolSettings, ToolView, Widget,
};

use crate::brush;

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
}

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
        let message = match walls::add_wall(cx.editor, cx.ids, &points, blocks) {
            Ok(id) => {
                cx.selection.set_wall(Some(id));
                "Wall added – keep clicking for the next one".to_string()
            }
            Err(e) => format!("Could not add the wall: {e}"),
        };
        cx.say(message);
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
        "Click wall points; click the last point again or press Enter to finish, the first point to close a room, Esc cancels. Points snap to the grid and to other walls (Ctrl: grid snapping off, walls still attract); walls join the walls they touch."
    }

    fn cursor(&self) -> Cursor {
        Cursor::Crosshair
    }

    fn inspects(&self, element: Element) -> bool {
        matches!(element, Element::Wall(_))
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
        let caption = if selected.is_some() {
            "Selected wall blocks"
        } else {
            "New walls block"
        };
        Panel {
            widgets: vec![
                Widget::Caption(caption.into()),
                Widget::Menu {
                    id: "blocks".into(),
                    options: PRESETS.iter().map(|p| p.1.to_string()).collect(),
                    selected: index,
                },
            ],
        }
    }

    fn panel_event(&mut self, cx: &mut ToolContext, event: &PanelEvent) {
        let PanelEvent::Menu { id, index } = event else {
            return;
        };
        let Some(&(blocks, _)) = PRESETS.get(*index).filter(|_| id == "blocks") else {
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

    fn settings(&self) -> ToolSettings {
        [("blocks".to_string(), self.preset.to_string())].into()
    }

    fn restore(&mut self, settings: &ToolSettings) {
        if let Some(i) = brush::option(&PRESETS, settings, "blocks") {
            self.preset = i;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Harness;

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
