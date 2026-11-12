//! The Portal tool: drag the entrance, then the target area (on this level
//! or, for stairs, after switching levels), or press Enter to leave it
//! unlinked (ADR-0033). Linking to other maps happens in the side panel.

use mapsloth_application::{portals, selection::Element, snap};
use mapsloth_domain::{
    geometry::{Point, Rect},
    id::LevelId,
};
use mapsloth_plugin_api::{
    Click, Cursor, Handled, PointerEvent, PointerPhase, Shape, Style, Tool, ToolContext, ToolKey,
    ToolView,
};

/// Draws portals.
#[derive(Debug, Default)]
pub struct PortalTool {
    /// A press and where it started (grid units).
    press: Option<(Click, Point)>,
    /// The area being dragged.
    rect: Option<Rect>,
    /// The entrance drawn and the level it is on, awaiting its target.
    entrance: Option<(Rect, LevelId)>,
}

impl PortalTool {
    fn create(cx: &mut ToolContext, entrance: Rect, from: LevelId, to: Option<Rect>) {
        let message = match portals::add_portal(cx.editor, cx.ids, entrance, from, to) {
            Ok(id) => {
                cx.selection.clear();
                cx.selection.set_portal(Some(id));
                "Portal added – name it and link it in the panel".to_string()
            }
            Err(e) => format!("Could not add the portal: {e}"),
        };
        cx.say(message);
    }

    /// An area was dragged: the first is the entrance, the second the target.
    fn dragged(&mut self, cx: &mut ToolContext, rect: Rect) {
        if rect.max.x - rect.min.x < 0.1 || rect.max.y - rect.min.y < 0.1 {
            return;
        }
        match self.entrance.take() {
            None => {
                self.entrance = Some((rect, cx.scene().level.id));
                cx.say("Now drag the target area (switch the level first for stairs), or press Enter to place it unlinked (link it to another map in the panel)");
            }
            Some((entrance, from)) => Self::create(cx, entrance, from, Some(rect)),
        }
    }
}

impl Tool for PortalTool {
    fn id(&self) -> &str {
        "mapsloth.portal"
    }

    fn name(&self) -> &str {
        "Portal"
    }

    fn shortcut(&self) -> Option<char> {
        Some('t')
    }

    fn hint(&self) -> &str {
        "Drag the entrance, then drag the target area (switch the level first for stairs), or press Enter to leave it unlinked; link it to another map on the right. Ctrl: snapping on/off."
    }

    fn cursor(&self) -> Cursor {
        Cursor::Crosshair
    }

    fn keeps(&self, element: Element) -> bool {
        matches!(element, Element::Portal(_))
    }

    fn deactivate(&mut self, _cx: &mut ToolContext) {
        *self = Self::default();
    }

    fn key(&mut self, cx: &mut ToolContext, key: ToolKey) -> Handled {
        match key {
            ToolKey::Enter => match self.entrance.take() {
                Some((entrance, from)) => {
                    Self::create(cx, entrance, from, None);
                    Handled::Yes
                }
                None => Handled::No,
            },
            ToolKey::Escape if self.entrance.is_some() || self.rect.is_some() => {
                *self = Self::default();
                cx.say("Portal cancelled");
                Handled::Yes
            }
            _ => Handled::No,
        }
    }

    fn pointer(&mut self, cx: &mut ToolContext, event: &PointerEvent) {
        match event.phase {
            PointerPhase::Press => self.press = Some((Click::press(event.screen), event.world)),
            PointerPhase::Drag => {
                if let Some((click, start)) = &mut self.press
                    && click.moved(event.screen)
                {
                    let view = cx.view();
                    let mode = view.snap(event.modifiers).mode;
                    let kind = view.scene.grid.kind;
                    self.rect = Some(Rect::spanning(
                        snap::snap_point_on(kind, *start, mode),
                        snap::snap_point_on(kind, event.world, mode),
                    ));
                }
            }
            PointerPhase::Release => {
                self.press = None;
                if let Some(rect) = self.rect.take() {
                    self.dragged(cx, rect);
                }
            }
            PointerPhase::Hover => {}
        }
    }

    fn overlay(&self, view: &ToolView) -> Vec<Shape> {
        let mut shapes = Vec::new();
        // The entrance shows on every level, so the target can be lined up
        // with it after switching levels (stairs).
        if let Some((rect, level)) = self.entrance {
            shapes.push(Shape::Rect {
                rect,
                style: Style::Highlight,
            });
            let text = if level == view.scene.level.id {
                "New portal".to_string()
            } else {
                let name = view
                    .scene
                    .levels()
                    .into_iter()
                    .find(|l| l.id == level)
                    .map_or_else(|| "another level".to_string(), |l| l.name.clone());
                format!("New portal (on level {name})")
            };
            shapes.push(Shape::Label { at: rect.min, text });
        }
        if let Some(rect) = self.rect {
            shapes.push(Shape::Rect {
                rect,
                style: Style::Draft,
            });
        }
        shapes
    }
}

#[cfg(test)]
mod tests {
    use mapsloth_application::levels;
    use mapsloth_domain::portal::Target;

    use super::*;
    use crate::testing::Harness;

    #[test]
    fn two_drags_make_a_linked_portal() {
        let mut h = Harness::new();
        let mut tool = PortalTool::default();
        h.drag_from(&mut tool, (1.0, 1.0), (3.0, 3.0));
        assert!(h.scene().portals.is_empty());
        assert_eq!(h.overlay(&tool).len(), 2, "the entrance and its label");
        h.drag_from(&mut tool, (10.0, 10.0), (12.0, 12.0));
        let portal = h.scene().portals.first().expect("a portal");
        assert!(matches!(portal.target, Target::Here(_)));
        assert_eq!(h.selection.portal(), Some(portal.id));
    }

    #[test]
    fn the_entrance_shows_on_other_levels_to_line_up_stairs() {
        let mut h = Harness::new();
        let mut tool = PortalTool::default();
        h.drag_from(&mut tool, (1.0, 1.0), (3.0, 3.0));
        levels::add_level(&mut h.editor, &mut h.ids, "Upstairs").unwrap();
        let other = h.scene().levels().last().unwrap().id;
        levels::switch_level(&mut h.editor, other).unwrap();
        let shapes = h.overlay(&tool);
        assert!(shapes.contains(&Shape::Label {
            at: Point::new(1.0, 1.0),
            text: "New portal (on level Ground floor)".into(),
        }));
        assert!(shapes.iter().any(|s| matches!(s, Shape::Rect { .. })));
    }

    #[test]
    fn enter_places_the_entrance_unlinked_and_esc_drops_it() {
        let mut h = Harness::new();
        let mut tool = PortalTool::default();
        assert_eq!(tool.key(&mut h.cx(), ToolKey::Enter), Handled::No);
        h.drag_from(&mut tool, (1.0, 1.0), (3.0, 3.0));
        assert_eq!(tool.key(&mut h.cx(), ToolKey::Escape), Handled::Yes);
        h.drag_from(&mut tool, (1.0, 1.0), (3.0, 3.0));
        assert_eq!(tool.key(&mut h.cx(), ToolKey::Enter), Handled::Yes);
        assert_eq!(h.scene().portals[0].target, Target::None);
    }

    #[test]
    fn a_click_without_dragging_draws_nothing() {
        let mut h = Harness::new();
        let mut tool = PortalTool::default();
        h.click(&mut tool, 4.0, 4.0);
        assert!(h.overlay(&tool).is_empty());
    }
}
