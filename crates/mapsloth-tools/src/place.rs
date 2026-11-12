//! The Place tool: click to place the asset picked in the browser, snapped
//! to the grid and to other objects; wall-mounted assets hang on walls. A
//! preview of the asset follows the cursor where a click would put it.

use mapsloth_application::{document::place_object, snap};
use mapsloth_domain::geometry::{Point, Transform};
use mapsloth_plugin_api::{
    Click, Cursor, Modifiers, Picture, PointerEvent, PointerPhase, Shape, Tool, ToolContext,
    ToolView,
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
}

/// Where the picked asset goes for a click at `world`, if one is picked.
fn target(view: &ToolView, world: Point, modifiers: Modifiers) -> Option<Transform> {
    let asset = view.picked_asset?;
    let (transform, _) = snap::placement(
        view.scene,
        view.assets,
        asset,
        world,
        &[],
        view.snap(modifiers),
        view.reach(WALL_MOUNT_REACH),
    );
    Some(transform)
}

impl Tool for PlaceTool {
    fn id(&self) -> &str {
        "mapsloth.place"
    }

    fn name(&self) -> &str {
        "Place"
    }

    fn shortcut(&self) -> Option<char> {
        Some('2')
    }

    fn hint(&self) -> &str {
        "Pick an asset on the right, then click the map or drag the asset onto it. It snaps to the grid and to other objects (Ctrl: snapping on/off); wall-mounted assets hang on nearby walls."
    }

    fn cursor(&self) -> Cursor {
        Cursor::Crosshair
    }

    fn deactivate(&mut self, _cx: &mut ToolContext) {
        self.cursor = None;
    }

    fn overlay(&self, view: &ToolView) -> Vec<Shape> {
        let (Some(asset), Some((cursor, modifiers))) = (view.picked_asset, self.cursor) else {
            return Vec::new();
        };
        let (Some(transform), Some(image)) =
            (target(view, cursor, modifiers), view.assets.texture(asset))
        else {
            return Vec::new();
        };
        let base = view.assets.base_size(asset);
        let size = Point::new(base.x * transform.scale.x, base.y * transform.scale.y);
        vec![Shape::Image {
            picture: Picture(image),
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
                    place(cx, event);
                }
            }
            PointerPhase::Hover => {}
        }
    }
}

/// Places the picked asset where `event` is.
fn place(cx: &mut ToolContext, event: &PointerEvent) {
    let Some(asset) = cx.picked_asset.cloned() else {
        cx.say("Pick an asset in the Assets panel first");
        return;
    };
    let Some(layer) = cx.target_layer else {
        cx.say("The map has no layer for objects");
        return;
    };
    let view = cx.view();
    let Some(transform) = target(&view, event.world, event.modifiers) else {
        return;
    };
    let appearance = view.appearance(&asset);
    let at = transform.position;
    let result = place_object(cx.editor, cx.ids, layer, asset, transform, appearance);
    cx.say(match result {
        Ok(_) => format!("Placed at x {:.1}, y {:.1}", at.x, at.y),
        Err(e) => format!("Could not place object: {e}"),
    });
}

#[cfg(test)]
mod tests {
    use mapsloth_domain::{geometry::Point, scene::ContentHash};

    use super::*;
    use crate::testing::Harness;

    #[test]
    fn a_click_places_the_picked_asset_snapped_in_one_step() {
        let mut h = Harness::new();
        let mut tool = PlaceTool::default();
        h.click(&mut tool, 3.0, 3.0);
        assert!(h.scene().objects.is_empty(), "nothing picked");
        h.picked_asset = ContentHash::parse(&format!("sha256-{}", "a".repeat(64)));
        h.click(&mut tool, 3.3, 3.2);
        let objects = &h.scene().objects;
        assert_eq!(objects.len(), 1);
        // A 1 × 1 placeholder fills a cell.
        assert_eq!(objects[0].transform.position, Point::new(3.5, 3.5));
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
            (Point::new(3.5, 3.5), Point::new(1.0, 1.0)),
            "snapped like a click"
        );
    }

    #[test]
    fn a_drag_places_nothing() {
        let mut h = Harness::new();
        let mut tool = PlaceTool::default();
        h.picked_asset = ContentHash::parse(&format!("sha256-{}", "a".repeat(64)));
        h.drag_from(&mut tool, (3.0, 3.0), (6.0, 3.0));
        assert!(h.scene().objects.is_empty());
    }
}
