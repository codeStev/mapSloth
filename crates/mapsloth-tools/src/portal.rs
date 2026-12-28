//! The Portal tool: drag the entrance, then the target area (on this level
//! or, for stairs, after switching levels), or press Enter to leave it
//! unlinked (ADR-0033). The panel sets the trigger of new portals and the
//! selected portal's label and trigger; linking to other maps happens in
//! the right dock (it needs the file dialog).

use mapsloth_application::{portals, selection::Element, snap};
use mapsloth_domain::{
    command::CommandError,
    geometry::{Point, Rect},
    id::{LevelId, PortalId},
    portal::{Anchor, Target, Trigger},
    scene::ContentHash,
};
use mapsloth_plugin_api::{
    AssetItem, Click, Cursor, Drops, Handled, Panel, PanelEvent, PointerEvent, PointerPhase, Shape,
    Style, Tool, ToolContext, ToolKey, ToolSettings, ToolView, Widget,
};

use crate::brush;

/// Triggers in menu order, with their names.
const TRIGGERS: [(Trigger, &str); 3] = [
    (Trigger::Enter, "On entering"),
    (Trigger::Interact, "On interaction"),
    (Trigger::Gm, "GM only"),
];

/// Draws portals.
#[derive(Debug, Default)]
pub struct PortalTool {
    /// A press and where it started (grid units).
    press: Option<(Click, Point)>,
    /// The area being dragged.
    rect: Option<Rect>,
    /// The entrance drawn and the level it is on, awaiting its target.
    entrance: Option<(Rect, LevelId)>,
    /// The selected portal's end a library click puts an image on: its
    /// target (else its entrance).
    target_end: bool,
    /// Trigger of new portals (index into [`TRIGGERS`]).
    trigger: usize,
}

impl PortalTool {
    fn create(&self, cx: &mut ToolContext, entrance: Rect, from: LevelId, to: Option<Rect>) {
        let trigger = TRIGGERS
            .get(self.trigger)
            .map_or_else(Default::default, |t| t.0);
        cx.editor.begin_transaction("add portal");
        let added = portals::add_portal(cx.editor, cx.ids, entrance, from, to).and_then(|id| {
            portals::edit_portal(cx.editor, id, |p| p.trigger = trigger).map(|()| id)
        });
        let message = match added {
            Ok(id) => {
                cx.editor.commit_transaction();
                cx.selection.clear();
                cx.selection.set_portal(Some(id));
                "Portal added – name it under Selected portal".to_string()
            }
            Err(e) => {
                let _ = cx.editor.rollback_transaction();
                format!("Could not add the portal: {e}")
            }
        };
        cx.say(message);
    }

    /// An area was dragged: the first is the entrance, the second the target.
    fn dragged(&mut self, cx: &mut ToolContext, rect: Rect) {
        if rect.max.x - rect.min.x < 0.1 || rect.max.y - rect.min.y < 0.1 {
            return;
        }
        // A target on the entrance would send whoever arrives off again.
        if let Some((entrance, from)) = self.entrance
            && from == cx.scene().level.id
            && entrance.overlaps(&rect)
        {
            cx.say("The target area lies on the entrance – drag it somewhere else, or switch the level first for stairs");
            return;
        }
        match self.entrance.take() {
            None => {
                self.entrance = Some((rect, cx.scene().level.id));
                cx.say(cx.view().says("Now drag the target area (switch the level first for stairs), or press Enter to place it unlinked (link it to another map in the panel)", "Now drag the target area (switch the level first for stairs), or Done to place it unlinked (link it to another map in the panel)"));
            }
            Some((entrance, from)) => self.create(cx, entrance, from, Some(rect)),
        }
    }
}

impl Tool for PortalTool {
    fn drafting(&self) -> bool {
        self.entrance.is_some() || self.rect.is_some()
    }

    fn id(&self) -> &str {
        "mapsloth.portal"
    }

    fn name(&self) -> &str {
        "Portal"
    }

    fn shortcut(&self) -> Option<char> {
        Some('t')
    }

    fn group(&self) -> &str {
        "structure"
    }

    fn icon(&self) -> &str {
        "M8 21V9a4 4 0 0 1 8 0v12M4 21h16"
    }

    fn hint(&self) -> &str {
        "Drag the entrance, then drag the target area (switch the level first for stairs), or press Enter to leave it unlinked; Backspace or Esc drops the entrance. Link it to another map on the right. Ctrl: snapping on/off."
    }
    fn touch_hint(&self) -> &str {
        "Drag the entrance, then drag the target area (switch the level first for stairs), or Done to leave it unlinked; Undo point or Cancel drops the entrance. Link it to another map in the panel."
    }

    fn cursor(&self) -> Cursor {
        Cursor::Crosshair
    }

    fn inspects(&self, element: Element) -> bool {
        matches!(element, Element::Portal(_))
    }

    fn deactivate(&mut self, _cx: &mut ToolContext) {
        self.press = None;
        self.rect = None;
        self.entrance = None;
    }

    fn key(&mut self, cx: &mut ToolContext, key: ToolKey) -> Handled {
        match key {
            ToolKey::Enter => match self.entrance.take() {
                Some((entrance, from)) => {
                    self.create(cx, entrance, from, None);
                    Handled::Yes
                }
                None => Handled::No,
            },
            ToolKey::Escape | ToolKey::Delete if self.entrance.is_some() || self.rect.is_some() => {
                self.deactivate(cx);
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
                let press = self.press.take();
                if let Some(rect) = self.rect.take() {
                    self.dragged(cx, rect);
                } else if press.is_some()
                    && self.entrance.is_none()
                    && let Some(id) = portals::portal_at(cx.scene(), event.world)
                {
                    cx.selection.clear();
                    cx.selection.set_portal(Some(id));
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

    fn panel(&self, view: &ToolView) -> Panel {
        let triggers = || TRIGGERS.iter().map(|t| t.1.to_string()).collect();
        let widgets = vec![
            Widget::Caption("New portals".into()),
            Widget::Menu {
                id: "trigger".into(),
                options: triggers(),
                selected: self.trigger,
            },
        ];
        let mut panel = Panel::new(widgets);
        if let Some(portal) = view.selection.portal().and_then(|id| view.scene.portal(id)) {
            panel.select([
                Widget::Caption("Selected portal".into()),
                Widget::TextField {
                    id: "label".into(),
                    label: String::new(),
                    value: portal.label.clone(),
                    placeholder: "Label".into(),
                    multiline: false,
                },
                Widget::Menu {
                    id: "sel-trigger".into(),
                    options: triggers(),
                    selected: TRIGGERS
                        .iter()
                        .position(|t| t.0 == portal.trigger)
                        .unwrap_or_default(),
                },
                Widget::Hint(portals::leads_to(view.scene, portal)),
                end_slot("sel-entrance", "Entrance", &portal.anchor, !self.target_end),
            ]);
            if let Target::Here(target) = &portal.target {
                panel
                    .widgets
                    .push(end_slot("sel-target", "Target", target, self.target_end));
            }
            panel.widgets.extend([
                Widget::Hint(
                    view.says("Pick an end, then click an image in the library (stairs, a ladder, a trapdoor) or drop one on it; it fills the area, turned with it.", "Pick an end, then tap an image in the Library (stairs, a ladder, a trapdoor); it fills the area, turned with it.")
                        .into(),
                ),
                Widget::Button {
                    id: "unlink".into(),
                    label: "Unlink".into(),
                    enabled: portal.target != Target::None,
                },
                Widget::Hint(
                    view.says(
                        "Link it to another map, or go to where it leads, in the right dock (Portal link).",
                        "Link it to another map, or go to where it leads, below (Portal link).",
                    )
                    .into(),
                ),
            ]);
        }
        panel
    }

    fn panel_event(&mut self, cx: &mut ToolContext, event: &PanelEvent) {
        let Some(id) = cx.selection.portal() else {
            if let PanelEvent::Menu { id, index } = event
                && id == "trigger"
                && *index < TRIGGERS.len()
            {
                self.trigger = *index;
            }
            return;
        };
        let result = match event {
            PanelEvent::Menu { id, index } if id == "trigger" && *index < TRIGGERS.len() => {
                self.trigger = *index;
                return;
            }
            PanelEvent::TextDone { id: field, text } if field == "label" => {
                let label = text.trim().to_string();
                portals::edit_portal(cx.editor, id, |p| p.label = label)
            }
            PanelEvent::Menu { id: menu, index } if menu == "sel-trigger" => {
                let Some(&(trigger, _)) = TRIGGERS.get(*index) else {
                    return;
                };
                portals::edit_portal(cx.editor, id, |p| p.trigger = trigger)
            }
            PanelEvent::Button { id: button } if button == "unlink" => {
                portals::edit_portal(cx.editor, id, |p| p.target = Target::None)
            }
            PanelEvent::ListPick { id: slot, .. }
                if slot == "sel-entrance" || slot == "sel-target" =>
            {
                self.target_end = slot == "sel-target";
                return;
            }
            PanelEvent::Drop {
                id: slot, asset, ..
            } if slot == "sel-entrance" || slot == "sel-target" => {
                self.target_end = slot == "sel-target";
                set_art(cx, id, self.target_end, Some(asset.clone()))
            }
            PanelEvent::Remove { id: slot, .. }
                if slot == "sel-entrance" || slot == "sel-target" =>
            {
                set_art(cx, id, slot == "sel-target", None)
            }
            _ => return,
        };
        cx.say(match result {
            Ok(()) => "Portal changed".to_string(),
            Err(e) => format!("Could not change the portal: {e}"),
        });
    }

    // An image for the selected portal's chosen end (ADR-0066).
    fn asset_picked(&mut self, cx: &mut ToolContext, asset: &ContentHash) -> Handled {
        let Some(id) = cx.selection.portal() else {
            cx.say(cx.view().says(
                "Select a portal first, then click its image",
                "Select a portal first, then tap its image",
            ));
            return Handled::Yes;
        };
        let result = set_art(cx, id, self.target_end, Some(asset.clone()));
        cx.say(match result {
            Ok(()) => "The portal's end shows the image".to_string(),
            Err(e) => format!("Could not change the portal: {e}"),
        });
        Handled::Yes
    }

    fn settings(&self) -> ToolSettings {
        [("trigger".to_string(), self.trigger.to_string())].into()
    }

    fn restore(&mut self, settings: &ToolSettings) {
        if let Some(i) = brush::option(&TRIGGERS, settings, "trigger") {
            self.trigger = i;
        }
    }
}

/// The image slot of a portal end.
fn end_slot(id: &str, caption: &str, end: &Anchor, chosen: bool) -> Widget {
    Widget::Assets {
        id: id.into(),
        items: vec![AssetItem {
            asset: end.art.clone(),
            caption: caption.into(),
            empty: "No image".into(),
            selected: chosen,
            ..AssetItem::default()
        }],
        empty: String::new(),
        removable: end.art.is_some(),
        drops: Drops::Items,
    }
}

/// Sets the image of portal `id`'s entrance or (`target`) its target.
fn set_art(
    cx: &mut ToolContext,
    id: PortalId,
    target: bool,
    art: Option<ContentHash>,
) -> Result<(), CommandError> {
    portals::edit_portal(cx.editor, id, |p| {
        if !target {
            p.anchor.art = art;
        } else if let Target::Here(t) = &mut p.target {
            t.art = art;
        }
    })
}

#[cfg(test)]
mod tests {
    use mapsloth_application::levels;
    use mapsloth_domain::portal::Target;

    use super::*;
    use crate::testing::Harness;

    #[test]
    fn each_end_of_the_selected_portal_takes_an_image() {
        let image =
            |c: char| ContentHash::parse(&format!("sha256-{}", c.to_string().repeat(64))).unwrap();
        let mut h = Harness::new();
        let mut tool = PortalTool::default();
        tool.asset_picked(&mut h.cx(), &image('a'));
        assert!(h.scene().portals.is_empty(), "nothing selected");
        h.drag_from(&mut tool, (1.0, 1.0), (3.0, 3.0));
        h.drag_from(&mut tool, (10.0, 10.0), (12.0, 12.0));
        // The entrance is chosen first; picking the target slot moves the
        // library click there; a drop goes where it lands.
        tool.asset_picked(&mut h.cx(), &image('b'));
        h.panel_event(
            &mut tool,
            PanelEvent::ListPick {
                id: "sel-target".into(),
                index: 0,
            },
        );
        tool.asset_picked(&mut h.cx(), &image('c'));
        let p = h.scene().portals[0].clone();
        let Target::Here(target) = &p.target else {
            panic!("linked here");
        };
        assert_eq!(
            (p.anchor.art.clone(), target.art.clone()),
            (Some(image('b')), Some(image('c')))
        );
        h.panel_event(
            &mut tool,
            PanelEvent::Remove {
                id: "sel-entrance".into(),
                index: 0,
            },
        );
        assert_eq!(h.scene().portals[0].anchor.art, None, "× takes it away");
    }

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
    fn a_target_on_the_entrance_is_refused_on_the_same_level_only() {
        let mut h = Harness::new();
        let mut tool = PortalTool::default();
        h.drag_from(&mut tool, (1.0, 1.0), (3.0, 3.0));
        h.drag_from(&mut tool, (2.0, 2.0), (4.0, 4.0));
        assert!(h.scene().portals.is_empty());
        assert!(tool.drafting(), "the entrance stays");
        // Stairs: the same spot, a level up.
        levels::add_level(&mut h.editor, &mut h.ids, "Upstairs").unwrap();
        let other = h.scene().levels().last().unwrap().id;
        levels::switch_level(&mut h.editor, other).unwrap();
        h.drag_from(&mut tool, (1.0, 1.0), (3.0, 3.0));
        assert_eq!(h.scene().portals.len(), 1);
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
    fn a_click_on_a_portal_selects_it() {
        let mut h = Harness::new();
        let mut tool = PortalTool::default();
        h.drag_from(&mut tool, (2.0, 2.0), (4.0, 4.0));
        h.drag_from(&mut tool, (10.0, 2.0), (12.0, 4.0));
        let id = h.selection.portal().unwrap();
        h.selection.clear_element();
        h.click(&mut tool, 20.0, 20.0);
        assert_eq!(h.selection.portal(), None);
        h.click(&mut tool, 11.0, 3.0);
        assert_eq!(h.selection.portal(), Some(id));
        assert_eq!(h.scene().portals.len(), 1);
    }

    #[test]
    fn a_click_without_dragging_draws_nothing() {
        let mut h = Harness::new();
        let mut tool = PortalTool::default();
        h.click(&mut tool, 4.0, 4.0);
        assert!(h.overlay(&tool).is_empty());
    }

    #[test]
    fn the_panel_sets_new_portals_and_edits_the_selected_one() {
        let mut h = Harness::new();
        let mut tool = PortalTool::default();
        h.panel_event(
            &mut tool,
            PanelEvent::Menu {
                id: "trigger".into(),
                index: 1,
            },
        );
        h.drag_from(&mut tool, (1.0, 1.0), (3.0, 3.0));
        assert_eq!(tool.key(&mut h.cx(), ToolKey::Enter), Handled::Yes);
        assert_eq!(h.scene().portals[0].trigger, Trigger::Interact);
        h.panel_event(
            &mut tool,
            PanelEvent::TextDone {
                id: "label".into(),
                text: " Cellar ".into(),
            },
        );
        h.panel_event(
            &mut tool,
            PanelEvent::Menu {
                id: "sel-trigger".into(),
                index: 2,
            },
        );
        let portal = &h.scene().portals[0];
        assert_eq!(
            (portal.label.as_str(), portal.trigger),
            ("Cellar", Trigger::Gm)
        );
        assert_eq!(tool.trigger, 1, "new portals unchanged");
    }
}
