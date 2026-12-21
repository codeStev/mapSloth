//! The Place tool: click to place the asset picked in the browser, snapped
//! to the grid and to other objects; wall-mounted assets hang on walls. A
//! preview of the asset follows the cursor where a click would put it;
//! Shift + wheel turns it by 90°, Alt + wheel freely (like the Stamp tool).
//! The placed object isn't selected: a palette colour picked next is for
//! the next object.

use std::{cell::RefCell, sync::Arc};

use mapsloth_application::{
    bake::with_appearance, document::place_object, ports::DecodedImage, snap,
};
use mapsloth_domain::{
    color::Appearance,
    geometry::{Point, Transform},
};
use mapsloth_plugin_api::{
    AssetItem, Click, Cursor, Drops, Handled, Modifiers, Panel, PanelEvent, Picture, PointerEvent,
    PointerPhase, Shape, Tool, ToolContext, ToolView, Widget,
};

/// How far (logical pixels) beyond its back edge a wall-mounted asset
/// looks for a wall to hang on.
pub const WALL_MOUNT_REACH: f64 = 24.0;

/// Places the picked asset.
#[derive(Debug, Default)]
pub struct PlaceTool {
    click: Option<Click>,
    /// The cursor over the map and the modifiers held there (preview).
    cursor: Option<(Point, Modifiers)>,
    /// Clockwise turn of new objects, in degrees.
    rotation: f64,
    /// The preview in the colour new objects get: the texture it was made
    /// from and that colour, so it is made again only when they change.
    preview: RefCell<Option<Preview>>,
}

/// The picked asset's texture as a new object of it looks.
#[derive(Debug)]
struct Preview {
    texture: Arc<DecodedImage>,
    appearance: Appearance,
    picture: Picture,
}

impl PlaceTool {
    /// Where the picked asset goes for a click at `world`, if one is
    /// picked: turned as set; one hanging on a wall is turned as set on top
    /// of the wall's turn.
    fn target(&self, view: &ToolView, world: Point, modifiers: Modifiers) -> Option<Transform> {
        let asset = view.picked_asset?;
        let placed = snap::place(
            view.scene,
            view.assets,
            asset,
            world,
            &[],
            view.placing_snap(modifiers),
            view.reach(WALL_MOUNT_REACH),
        );
        let mut transform = placed.transform;
        // Hanging on a wall, the turn adds to the wall's (which faces it
        // away from the wall); else it is the turn.
        transform.rotation = if placed.on_wall {
            (transform.rotation + self.rotation).rem_euclid(360.0)
        } else {
            self.rotation
        };
        Some(transform)
    }

    fn turn(&mut self, cx: &mut ToolContext, degrees: f64) {
        let turned = (self.rotation + degrees).rem_euclid(360.0);
        // Land exactly on whole degrees after many small turns.
        self.rotation = if (turned - turned.round()).abs() < 1e-6 {
            turned.round() % 360.0
        } else {
            turned
        };
        cx.say(format!("New objects turned {:.0}°", self.rotation));
    }

    /// Places the picked asset where `event` is. It isn't selected, so a
    /// palette colour picked next is for the next object only.
    fn place(&self, cx: &mut ToolContext, event: &PointerEvent) {
        let Some(asset) = cx.picked_asset.cloned() else {
            cx.say("Pick an asset in the library first");
            return;
        };
        let Some(layer) = cx.target_layer else {
            cx.say("The map has no layer for objects");
            return;
        };
        let view = cx.view();
        let Some(transform) = self.target(&view, event.world, event.modifiers) else {
            return;
        };
        let appearance = view.appearance(&asset);
        let at = transform.position;
        let result = place_object(cx.editor, cx.ids, layer, asset, transform, appearance);
        let message = match result {
            Ok(_) if cx.touch => format!(
                "Placed at x {:.1}, y {:.1} – Undo takes it back, Select edits it",
                at.x, at.y
            ),
            Ok(_) => format!(
                "Placed at x {:.1}, y {:.1} – Ctrl+Z takes it back, Select (1) edits it",
                at.x, at.y
            ),
            Err(e) => format!("Could not place object: {e}"),
        };
        cx.say(message);
    }
}

impl Tool for PlaceTool {
    fn id(&self) -> &str {
        "mapsloth.place"
    }

    fn name(&self) -> &str {
        "Place"
    }

    fn shortcut(&self) -> Option<char> {
        Some('3')
    }

    fn group(&self) -> &str {
        "objects"
    }

    fn asset_category(&self) -> &str {
        "objects"
    }

    fn icon(&self) -> &str {
        "M12 3l8 4.5v9L12 21l-8-4.5v-9zM12 12l8-4.5M12 12v9M12 12L4 7.5"
    }

    fn hint(&self) -> &str {
        "Pick an asset on the right, then click the map or drag the asset onto it. It goes where you put it (Ctrl: snapped to the grid), snapping to other objects if that is on; wall-mounted assets hang on nearby walls. Shift + wheel turns it by 90°, Alt + wheel freely."
    }
    fn touch_hint(&self) -> &str {
        "Pick an asset in the Library, then tap the map. It goes where you put it, snapping to other objects if that is on; wall-mounted assets hang on nearby walls. The Turn slider turns it."
    }

    fn cursor(&self) -> Cursor {
        Cursor::Crosshair
    }

    fn deactivate(&mut self, _cx: &mut ToolContext) {
        self.cursor = None;
    }

    fn wheel(&mut self, cx: &mut ToolContext, delta: f64, modifiers: Modifiers) -> Handled {
        if modifiers.shift {
            self.turn(cx, if delta > 0.0 { 90.0 } else { -90.0 });
            Handled::Yes
        } else if modifiers.alt {
            self.turn(cx, delta / 24.0);
            Handled::Yes
        } else {
            Handled::No
        }
    }

    fn overlay(&self, view: &ToolView) -> Vec<Shape> {
        let (Some(asset), Some((cursor, modifiers))) = (view.picked_asset, self.cursor) else {
            return Vec::new();
        };
        let (Some(transform), Some(texture)) = (
            self.target(view, cursor, modifiers),
            view.assets.texture(asset),
        ) else {
            return Vec::new();
        };
        let base = view.assets.base_size(asset);
        let size = Point::new(base.x * transform.scale.x, base.y * transform.scale.y);
        // Colorable and tintable assets show the colour they will get.
        let appearance = view.appearance(asset);
        let mut preview = self.preview.borrow_mut();
        let fresh = preview
            .as_ref()
            .is_some_and(|p| Arc::ptr_eq(&p.texture, &texture) && p.appearance == appearance);
        if !fresh {
            *preview = Some(Preview {
                picture: Picture(Arc::new(with_appearance(&texture, &appearance))),
                texture,
                appearance,
            });
        }
        let Some(picture) = preview.as_ref().map(|p| p.picture.clone()) else {
            return Vec::new();
        };
        vec![Shape::Image {
            picture,
            at: transform.position,
            origin: Point::new(size.x / 2.0, size.y / 2.0),
            size,
            rotation: transform.rotation,
        }]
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
                    self.place(cx, event);
                }
            }
            PointerPhase::Hover => {}
        }
    }

    fn panel(&self, view: &ToolView) -> Panel {
        let layer = view
            .target_layer
            .and_then(|id| view.scene.layer(id))
            .map_or_else(|| "none".to_string(), |l| l.name.clone());
        Panel::new(vec![
            Widget::Caption("Next object".into()),
            Widget::Assets {
                id: "asset".into(),
                items: vec![AssetItem {
                    asset: view.picked_asset.cloned(),
                    caption: "Picked asset".into(),
                    empty: view
                        .says("Pick one on the right", "Pick one in the Library")
                        .into(),
                    selected: false,
                    color: view.color,
                    adds: false,
                }],
                empty: String::new(),
                removable: false,
                drops: Drops::None,
            },
            Widget::Slider {
                id: "turn".into(),
                label: format!("Turn: {:.0}°", self.rotation),
                min: 0.0,
                max: 360.0,
                value: self.rotation,
            },
            Widget::Hint(
                view.says(
                    "Shift + wheel turns by 90°, Alt + wheel freely.",
                    "The Turn slider turns the next object.",
                )
                .into(),
            ),
            Widget::Button {
                id: "unturn".into(),
                label: "Don't turn".into(),
                enabled: self.rotation != 0.0,
            },
            Widget::Hint(if view.touch {
                format!(
                    "Goes on layer “{layer}” (tap another in the Layers list); the palette colours it."
                )
            } else {
                format!(
                    "Goes on layer “{layer}” (click another in the Layers list); the palette colours it."
                )
            }),
        ])
    }

    fn panel_event(&mut self, _cx: &mut ToolContext, event: &PanelEvent) {
        match event {
            PanelEvent::Slider { id, value } if id == "turn" => {
                self.rotation = value.clamp(0.0, 360.0) % 360.0;
            }
            PanelEvent::Button { id } if id == "unturn" => self.rotation = 0.0,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use mapsloth_domain::{color::Color, geometry::Point, scene::ContentHash};

    use super::*;
    use crate::testing::Harness;

    #[test]
    fn a_click_places_the_picked_asset_where_it_is_put_in_one_step() {
        let mut h = Harness::new();
        let mut tool = PlaceTool::default();
        h.click(&mut tool, 3.0, 3.0);
        assert!(h.scene().objects.is_empty(), "nothing picked");
        h.picked_asset = ContentHash::parse(&format!("sha256-{}", "a".repeat(64)));
        h.click(&mut tool, 3.3, 3.2);
        let objects = &h.scene().objects;
        assert_eq!(objects.len(), 1);
        // Where it was put; Ctrl snaps it (a 1 × 1 placeholder fills a cell).
        assert_eq!(objects[0].transform.position, Point::new(3.3, 3.2));
        h.modifiers.ctrl = true;
        h.click(&mut tool, 5.3, 5.2);
        assert_eq!(
            h.scene().objects[1].transform.position,
            Point::new(5.5, 5.5)
        );
        h.modifiers.ctrl = false;
        assert!(h.editor.undo().unwrap());
        assert!(
            h.selection.is_empty(),
            "not selected: a colour picked next is for the next object"
        );
        assert!(h.editor.undo().unwrap());
        assert!(h.scene().objects.is_empty());
    }

    #[test]
    fn the_picked_asset_follows_the_cursor_where_a_click_would_put_it() {
        let mut h = Harness::new();
        h.textured = true;
        let mut tool = PlaceTool::default();
        let hover = |h: &mut Harness, tool: &mut PlaceTool| {
            let screen = h.at(3.3, 3.2);
            let event = PointerEvent {
                phase: PointerPhase::Hover,
                button: mapsloth_plugin_api::Button::Left,
                world: Point::new(3.3, 3.2),
                screen,
                modifiers: Modifiers::default(),
                pressure: None,
                kind: mapsloth_plugin_api::PointerKind::Mouse,
            };
            tool.pointer(&mut h.cx(), &event);
        };
        hover(&mut h, &mut tool);
        assert!(h.overlay(&tool).is_empty(), "nothing picked, no preview");
        h.picked_asset = ContentHash::parse(&format!("sha256-{}", "a".repeat(64)));
        hover(&mut h, &mut tool);
        let shapes = h.overlay(&tool);
        let [Shape::Image { at, size, .. }] = shapes.as_slice() else {
            panic!("{shapes:?}")
        };
        assert_eq!(
            (*at, *size),
            (Point::new(3.3, 3.2), Point::new(1.0, 1.0)),
            "where a click puts it"
        );
    }

    #[test]
    fn the_preview_shows_the_colour_new_objects_get() {
        let mut h = Harness::new();
        h.colorable = true;
        h.picked_asset = ContentHash::parse(&format!("sha256-{}", "a".repeat(64)));
        let mut tool = PlaceTool::default();
        let event = PointerEvent {
            phase: PointerPhase::Hover,
            button: mapsloth_plugin_api::Button::Left,
            world: Point::new(3.3, 3.2),
            screen: h.at(3.3, 3.2),
            modifiers: Modifiers::default(),
            pressure: None,
            kind: mapsloth_plugin_api::PointerKind::Mouse,
        };
        tool.pointer(&mut h.cx(), &event);
        let first_pixel = |shapes: &[Shape]| match shapes {
            [Shape::Image { picture, .. }] => picture.0.rgba[..4].to_vec(),
            other => panic!("{other:?}"),
        };
        assert_eq!(
            first_pixel(&h.overlay(&tool)),
            [255, 0, 0, 255],
            "no colour: the mask as it is"
        );
        h.color = Some(Color::rgb(0, 128, 255));
        let shapes = h.overlay(&tool);
        assert_eq!(
            first_pixel(&shapes),
            [0, 128, 255, 255],
            "the palette colour"
        );
        assert_eq!(h.overlay(&tool), shapes, "made once, then reused");
    }

    #[test]
    fn a_drag_places_nothing() {
        let mut h = Harness::new();
        let mut tool = PlaceTool::default();
        h.picked_asset = ContentHash::parse(&format!("sha256-{}", "a".repeat(64)));
        h.drag_from(&mut tool, (3.0, 3.0), (6.0, 3.0));
        assert!(h.scene().objects.is_empty());
    }

    #[test]
    fn the_wheel_turns_what_is_placed_next() {
        let mut h = Harness::new();
        let mut tool = PlaceTool::default();
        h.picked_asset = ContentHash::parse(&format!("sha256-{}", "a".repeat(64)));
        let shift = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        assert_eq!(tool.wheel(&mut h.cx(), 120.0, shift), Handled::Yes);
        assert_eq!(
            tool.wheel(&mut h.cx(), 120.0, Modifiers::default()),
            Handled::No,
            "zooms"
        );
        h.click(&mut tool, 3.0, 3.0);
        assert_eq!(h.scene().objects[0].transform.rotation, 90.0);
    }

    #[test]
    fn a_wall_mounted_asset_takes_the_turn_on_top_of_the_walls() {
        let mut h = Harness::new();
        h.wall_mounted = true;
        h.wall(&[(2.0, 10.0), (12.0, 10.0)]);
        let mut tool = PlaceTool::default();
        h.picked_asset = ContentHash::parse(&format!("sha256-{}", "a".repeat(64)));
        h.click(&mut tool, 5.0, 9.6);
        let wall = h.scene().objects[0].transform.rotation;
        h.panel_event(
            &mut tool,
            PanelEvent::Slider {
                id: "turn".into(),
                value: 45.0,
            },
        );
        h.click(&mut tool, 5.0, 3.0);
        assert_eq!(
            h.scene().objects[1].transform.rotation,
            45.0,
            "away from walls"
        );
        h.click(&mut tool, 8.0, 9.6);
        let hung = h.scene().objects[2].transform.rotation;
        assert_eq!(
            hung,
            (wall + 45.0).rem_euclid(360.0),
            "on a wall: {wall} + 45"
        );
    }
}
