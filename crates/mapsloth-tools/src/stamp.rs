//! The Stamp tool: save the selection as a prefab, pick one, turn it and
//! click to place copies (ADR-0034).

use std::sync::Arc;

use mapsloth_application::{
    ports::{AssetImages, AssetLookup, PrefabInfo, PrefabStore},
    prefabs,
    selection::Element,
    snap,
};
use mapsloth_domain::{color::Color, geometry::Point, id::LightId, scene::Scene};
use mapsloth_plugin_api::{
    AssetItem, Click, Drops, Handled, Modifiers, Panel, PanelEvent, Picture, PointerEvent,
    PointerPhase, Shape, Tool, ToolContext, ToolKey, ToolView, Widget,
};

/// Largest side of a preview image in pixels.
const PREVIEW_SIDE: f64 = 1024.0;

/// A prefab baked into an image, shown under the cursor and in the panel.
struct Preview {
    picture: Picture,
    origin: Point,
    size: Point,
}

/// Saves, picks and stamps prefabs.
pub struct StampTool {
    store: Box<dyn PrefabStore>,
    images: Arc<dyn AssetImages>,
    list: Vec<PrefabInfo>,
    /// Index into `list` and the loaded prefab.
    picked: Option<(usize, Scene)>,
    /// The part of the picked prefab a palette colour recolours (index
    /// into `prefabs::parts`).
    part: Option<usize>,
    /// Clockwise turn of new copies, in degrees.
    rotation: f64,
    preview: Option<Preview>,
    /// The name typed for a new prefab.
    name: String,
    click: Option<Click>,
    /// The cursor over the map and the modifiers held there.
    cursor: Option<(Point, Modifiers)>,
}

/// Bakes `prefab` for the previews.
fn preview(prefab: &Scene, assets: &dyn AssetLookup, images: &dyn AssetImages) -> Option<Preview> {
    let p = prefabs::preview(prefab, assets, images, PREVIEW_SIDE)?;
    Some(Preview {
        picture: Picture(Arc::new(p.image)),
        origin: p.origin,
        size: p.size,
    })
}

/// Where a stamp at `world` lands: snapped unless Ctrl is held.
fn target(view: &ToolView, world: Point, modifiers: Modifiers) -> Point {
    snap::snap_point_on(view.scene.grid.kind, world, view.snap(modifiers).mode)
}

impl StampTool {
    /// Keeps prefabs in `store`; previews decode assets with `images`.
    pub fn new(store: Box<dyn PrefabStore>, images: Arc<dyn AssetImages>) -> Self {
        let list = store.list().unwrap_or_default();
        Self {
            store,
            images,
            list,
            picked: None,
            part: None,
            rotation: 0.0,
            preview: None,
            name: String::new(),
            click: None,
            cursor: None,
        }
    }

    fn reload(&mut self, cx: &mut ToolContext) {
        match self.store.list() {
            Ok(list) => self.list = list,
            Err(e) => cx.say(format!("Could not read the stamps: {e}")),
        }
        self.picked = None;
        self.part = None;
        self.preview = None;
    }

    fn pick(&mut self, cx: &mut ToolContext, index: usize) {
        let Some(info) = self.list.get(index) else {
            return;
        };
        match self.store.load(&info.key) {
            Ok(prefab) => {
                cx.say(format!("Click to stamp “{}”", prefab.name));
                self.preview = preview(&prefab, cx.assets, self.images.as_ref());
                self.picked = Some((index, prefab));
                self.part = None;
            }
            Err(e) => cx.say(format!("Could not open the stamp: {e}")),
        }
    }

    fn save(&mut self, cx: &mut ToolContext) {
        let name = self.name.trim();
        let name = if name.is_empty() { "Stamp" } else { name }.to_string();
        // Only a light the user selected comes along, never ones lying nearby.
        let lights: Vec<LightId> = cx.selection.light().into_iter().collect();
        let Some(prefab) =
            prefabs::capture(cx.editor.scene(), cx.selection, &lights, &name, cx.ids)
        else {
            cx.say("Select the objects for the stamp first (Select tool)");
            return;
        };
        match self.store.save(&prefab) {
            Ok(key) => {
                self.reload(cx);
                if let Some(index) = self.list.iter().position(|p| p.key == key) {
                    self.pick(cx, index);
                }
                cx.say(format!(
                    "Saved stamp “{name}” ({} objects, {} lights) – click to place it",
                    prefab.objects.len(),
                    prefab.lights.len()
                ));
            }
            Err(e) => cx.say(format!("Could not save the stamp: {e}")),
        }
    }

    /// Renames the picked stamp (same id, so the same file) and keeps it picked.
    fn rename(&mut self, cx: &mut ToolContext, name: &str) {
        let name = name.trim();
        let Some((_, picked)) = &self.picked else {
            return;
        };
        if name.is_empty() {
            cx.say("A stamp needs a name");
            return;
        }
        if picked.name == name {
            return;
        }
        let mut prefab = picked.clone();
        let old = std::mem::replace(&mut prefab.name, name.to_string());
        match self.store.save(&prefab) {
            Ok(key) => {
                match self.store.list() {
                    Ok(list) => self.list = list,
                    Err(e) => cx.say(format!("Could not read the stamps: {e}")),
                }
                let index = self.list.iter().position(|p| p.key == key).unwrap_or(0);
                self.picked = Some((index, prefab));
                cx.say(format!("Renamed “{old}” to “{name}”"));
            }
            Err(e) => cx.say(format!("Could not save the stamp: {e}")),
        }
    }

    fn delete(&mut self, cx: &mut ToolContext) {
        let Some((index, _)) = self.picked.take() else {
            return;
        };
        self.part = None;
        let Some(info) = self.list.get(index).cloned() else {
            return;
        };
        match self.store.remove(&info.key) {
            Ok(()) => cx.say(format!("Deleted stamp “{}”", info.name)),
            Err(e) => cx.say(format!("Could not delete the stamp: {e}")),
        }
        self.reload(cx);
    }

    /// Takes part `index` (an asset, or after them the lights) out of the
    /// picked prefab and stores it again.
    fn remove_part(&mut self, cx: &mut ToolContext, index: usize) {
        let Some((_, prefab)) = &self.picked else {
            return;
        };
        let mut prefab = prefab.clone();
        let parts = prefabs::parts(&prefab);
        let what = match parts.get(index) {
            Some((hash, _)) => {
                prefabs::remove_part(&mut prefab, Some(hash));
                "the asset"
            }
            None if index == parts.len() && !prefab.lights.is_empty() => {
                prefabs::remove_part(&mut prefab, None);
                "its lights"
            }
            None => return,
        };
        match self.store.save(&prefab) {
            Ok(_) => {
                self.preview = preview(&prefab, cx.assets, self.images.as_ref());
                if let Some((_, picked)) = self.picked.as_mut() {
                    *picked = prefab;
                }
                self.part = None;
                cx.say(format!("Took {what} out of the stamp"));
            }
            Err(e) => cx.say(format!("Could not save the stamp: {e}")),
        }
    }

    /// Clicking part `index` of the picked prefab chooses it for the next
    /// palette colour (again: lets it go); only colourable assets.
    fn choose_part(&mut self, cx: &mut ToolContext, index: usize) {
        let Some((_, prefab)) = &self.picked else {
            return;
        };
        if self.part == Some(index) {
            self.part = None;
            return;
        }
        let Some((hash, _)) = prefabs::parts(prefab).into_iter().nth(index) else {
            return;
        };
        if cx.assets.colorable(&hash) || cx.assets.tintable(&hash) {
            self.part = Some(index);
            cx.say("Pick a palette colour to recolour this asset in the stamp");
        } else {
            cx.say("This asset can't be coloured");
        }
    }

    /// Gives every copy of the chosen part's asset in the picked prefab
    /// `color` (`None`: its own colours) and stores the prefab again.
    fn recolor_part(&mut self, cx: &mut ToolContext, color: Option<Color>) -> Handled {
        let (Some(index), Some((_, prefab))) = (self.part, &self.picked) else {
            return Handled::No;
        };
        let Some((hash, _)) = prefabs::parts(prefab).into_iter().nth(index) else {
            return Handled::No;
        };
        let appearance = cx.view().appearance_in(&hash, color);
        let mut prefab = prefab.clone();
        for o in prefab.objects.iter_mut().filter(|o| o.asset == hash) {
            o.appearance = appearance;
        }
        match self.store.save(&prefab) {
            Ok(_) => {
                self.preview = preview(&prefab, cx.assets, self.images.as_ref());
                if let Some((_, picked)) = self.picked.as_mut() {
                    *picked = prefab;
                }
                cx.say(match color {
                    Some(_) => "Recoloured the asset in the stamp",
                    None => "The asset has its own colours again in the stamp",
                });
            }
            Err(e) => cx.say(format!("Could not save the stamp: {e}")),
        }
        Handled::Yes
    }

    fn turn(&mut self, cx: &mut ToolContext, degrees: f64) {
        let turned = (self.rotation + degrees).rem_euclid(360.0);
        // Land exactly on whole degrees near 0/90/180/270 after many small turns.
        self.rotation = if (turned - turned.round()).abs() < 1e-6 {
            turned.round() % 360.0
        } else {
            turned
        };
        cx.say(format!("Stamps turned {:.0}°", self.rotation));
    }

    fn place(&mut self, cx: &mut ToolContext, event: &PointerEvent) {
        let at = target(&cx.view(), event.world, event.modifiers);
        let Some((_, prefab)) = &self.picked else {
            cx.say("Pick a stamp in the tool panel first");
            return;
        };
        let Some(layer) = cx.target_layer else {
            cx.say("The map has no layer for objects");
            return;
        };
        let result = prefabs::stamp(cx.editor, layer, cx.ids, prefab, at, self.rotation);
        let message = match result {
            Ok(_) => {
                // Like the Place tool: nothing is selected after stamping,
                // so a palette colour picked next recolours nothing placed.
                cx.selection.clear();
                cx.selection.set_light(None);
                format!("Stamped “{}” – Ctrl+Z takes it back", prefab.name)
            }
            Err(e) => format!("Could not place the stamp: {e}"),
        };
        cx.say(message);
    }
}

impl Tool for StampTool {
    fn id(&self) -> &str {
        "mapsloth.stamp"
    }

    fn name(&self) -> &str {
        "Stamp"
    }

    fn shortcut(&self) -> Option<char> {
        Some('5')
    }

    fn group(&self) -> &str {
        "objects"
    }

    fn icon(&self) -> &str {
        "M9 3h6v5l3 3v3H6v-3l3-3zM5 18h14v3H5z"
    }

    fn hint(&self) -> &str {
        "Pick a stamp, then click the map to place a copy (Ctrl: snapping on/off). Shift + wheel turns it by 90°, Alt + wheel freely. Save new stamps from the selection in the tool panel; rename the picked one under Picked stamp."
    }

    fn keeps_objects(&self) -> bool {
        true
    }

    // A selected light goes into a new prefab.
    fn keeps(&self, element: Element) -> bool {
        matches!(element, Element::Light(_))
    }

    fn deactivate(&mut self, _cx: &mut ToolContext) {
        self.click = None;
        self.cursor = None;
    }

    fn key(&mut self, cx: &mut ToolContext, key: ToolKey) -> Handled {
        if key != ToolKey::Escape || self.picked.is_none() {
            return Handled::No;
        }
        self.picked = None;
        self.part = None;
        self.preview = None;
        cx.say("No stamp picked");
        Handled::Yes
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

    fn overlay(&self, view: &ToolView) -> Vec<Shape> {
        let (Some(p), Some((cursor, modifiers))) = (&self.preview, self.cursor) else {
            return Vec::new();
        };
        vec![Shape::Image {
            picture: p.picture.clone(),
            at: target(view, cursor, modifiers),
            origin: p.origin,
            size: p.size,
            rotation: self.rotation,
        }]
    }

    fn takes_prefabs(&self) -> bool {
        true
    }

    fn prefab_picked(&mut self, cx: &mut ToolContext, key: &str) {
        // The library reads the store itself: it may know stamps this
        // list doesn't yet (saved by the MCP server).
        if !self.list.iter().any(|p| p.key == key) {
            match self.store.list() {
                Ok(list) => self.list = list,
                Err(e) => cx.say(format!("Could not read the stamps: {e}")),
            }
        }
        match self.list.iter().position(|p| p.key == key) {
            Some(index) => self.pick(cx, index),
            None => cx.say("That stamp is gone"),
        }
    }

    fn color_target(&self, _view: &ToolView) -> Option<String> {
        self.part
            .map(|_| "A colour recolours the chosen asset in the stamp".into())
    }

    fn color_picked(&mut self, cx: &mut ToolContext, color: Option<Color>) -> Handled {
        self.recolor_part(cx, color)
    }

    fn panel(&self, view: &ToolView) -> Panel {
        let picked = self.picked.as_ref().map(|(i, _)| *i);
        let mut widgets = vec![
            Widget::TextField {
                id: "name".into(),
                label: String::new(),
                value: self.name.clone(),
                placeholder: "Stamp name".into(),
                multiline: false,
            },
            Widget::Button {
                id: "save".into(),
                label: "Save the selection as a stamp".into(),
                enabled: !view.selection.is_empty(),
            },
        ];
        if self.picked.is_none() {
            widgets.push(Widget::Caption(if self.list.is_empty() {
                "No stamps yet".into()
            } else {
                "Pick a stamp in the library's Stamps tab".into()
            }));
        }
        if let Some(p) = &self.preview {
            widgets.push(Widget::Image {
                picture: p.picture.clone(),
                rotation: self.rotation,
            });
        }
        if let Some((_, prefab)) = &self.picked {
            let count = |n: usize| {
                if n > 1 {
                    format!("×{n}")
                } else {
                    String::new()
                }
            };
            let mut items: Vec<AssetItem> = prefabs::parts(prefab)
                .into_iter()
                .enumerate()
                .map(|(i, (hash, n))| {
                    // The colour its first copy shows.
                    let color = prefab
                        .objects
                        .iter()
                        .find(|o| o.asset == hash)
                        .and_then(|o| o.appearance.mask_color.or(o.appearance.tint));
                    AssetItem {
                        asset: Some(hash),
                        caption: count(n),
                        selected: self.part == Some(i),
                        color,
                        ..AssetItem::default()
                    }
                })
                .collect();
            if !prefab.lights.is_empty() {
                items.push(AssetItem {
                    asset: None,
                    caption: count(prefab.lights.len()),
                    empty: "Lights".into(),
                    selected: false,
                    color: None,
                    adds: false,
                });
            }
            widgets.extend([
                Widget::Caption("Picked stamp".into()),
                Widget::TextField {
                    id: "rename".into(),
                    label: String::new(),
                    value: prefab.name.clone(),
                    placeholder: "Stamp name".into(),
                    multiline: false,
                },
                Widget::Caption("In this stamp (× takes it out)".into()),
                Widget::Assets {
                    id: "parts".into(),
                    items,
                    empty: String::new(),
                    removable: true,
                    drops: Drops::None,
                },
                Widget::Hint(
                    "Click a colourable asset, then a palette colour to recolour it in the stamp."
                        .into(),
                ),
            ]);
        }
        widgets.extend([
            Widget::Slider {
                id: "turn".into(),
                label: format!("Turn: {:.0}°", self.rotation),
                min: 0.0,
                max: 360.0,
                value: self.rotation,
            },
            Widget::Hint("Shift + wheel turns by 90°, Alt + wheel freely.".into()),
            Widget::Button {
                id: "unturn".into(),
                label: "Don't turn".into(),
                enabled: self.rotation != 0.0,
            },
            Widget::Button {
                id: "delete".into(),
                label: "Delete stamp".into(),
                enabled: picked.is_some(),
            },
        ]);
        Panel::new(widgets)
    }

    fn panel_event(&mut self, cx: &mut ToolContext, event: &PanelEvent) {
        match event {
            PanelEvent::Text { id, text } if id == "name" => self.name = text.clone(),
            PanelEvent::TextDone { id, text } if id == "name" => {
                self.name = text.clone();
                if !cx.selection.is_empty() {
                    self.save(cx);
                }
            }
            PanelEvent::TextDone { id, text } if id == "rename" => self.rename(cx, text),
            PanelEvent::Button { id } => match id.as_str() {
                "save" => self.save(cx),
                "unturn" => self.rotation = 0.0,
                "delete" => self.delete(cx),
                _ => {}
            },
            PanelEvent::Slider { id, value } if id == "turn" => {
                self.rotation = value.clamp(0.0, 360.0) % 360.0;
            }
            PanelEvent::ListPick { id, index } if id == "parts" => self.choose_part(cx, *index),
            PanelEvent::Remove { id, index } if id == "parts" => self.remove_part(cx, *index),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use mapsloth_application::{
        document::place_object,
        ports::{AssetError, DecodedImage},
        testing::MemoryPrefabStore,
    };
    use mapsloth_domain::{
        geometry::Transform,
        id::{LayerId, ObjectId},
        scene::ContentHash,
    };

    use super::*;
    use crate::testing::Harness;

    /// Every asset is a grey square.
    struct Grey;

    impl AssetImages for Grey {
        fn decode(&self, _: &ContentHash, _: u32) -> Result<DecodedImage, AssetError> {
            Ok(DecodedImage {
                width: 4,
                height: 4,
                rgba: vec![128; 64],
            })
        }
    }

    fn tool(store: &MemoryPrefabStore) -> StampTool {
        StampTool::new(Box::new(store.clone()), Arc::new(Grey))
    }

    fn with_object(h: &mut Harness, x: f64, y: f64) -> ObjectId {
        let asset = ContentHash::parse(&format!("sha256-{}", "a".repeat(64))).unwrap();
        let t = Transform::at(Point::new(x, y));
        let id = place_object(
            &mut h.editor,
            &mut h.ids,
            LayerId(1),
            asset,
            t,
            Default::default(),
        );
        id.unwrap()
    }

    #[test]
    fn the_picked_stamp_is_renamed_in_place_and_stays_picked() {
        let store = MemoryPrefabStore::default();
        let mut h = Harness::new();
        let mut tool = tool(&store);
        let id = with_object(&mut h, 2.5, 2.5);
        h.selection.set([id]);
        h.panel_event(
            &mut tool,
            PanelEvent::TextDone {
                id: "name".into(),
                text: "Crate".into(),
            },
        );
        h.panel_event(
            &mut tool,
            PanelEvent::Slider {
                id: "turn".into(),
                value: 90.0,
            },
        );
        h.panel_event(
            &mut tool,
            PanelEvent::TextDone {
                id: "rename".into(),
                text: "  Crate stack ".into(),
            },
        );
        assert_eq!(tool.list.len(), 1, "renamed, not copied");
        assert_eq!(tool.list[0].name, "Crate stack");
        let (_, picked) = tool.picked.as_ref().expect("still picked");
        assert_eq!(picked.name, "Crate stack");
        assert_eq!(tool.rotation, 90.0, "the turn stays");
        // An empty name is refused.
        h.panel_event(
            &mut tool,
            PanelEvent::TextDone {
                id: "rename".into(),
                text: " ".into(),
            },
        );
        assert_eq!(tool.list[0].name, "Crate stack");
    }

    #[test]
    fn the_selection_becomes_a_prefab_that_stamps_in_one_step() {
        let store = MemoryPrefabStore::default();
        let mut h = Harness::new();
        let mut tool = tool(&store);
        let id = with_object(&mut h, 2.5, 2.5);
        h.selection.set([id]);
        h.panel_event(
            &mut tool,
            PanelEvent::TextDone {
                id: "name".into(),
                text: "Crate".into(),
            },
        );
        assert_eq!(tool.list.len(), 1);
        assert!(
            tool.picked.is_some() && tool.preview.is_some(),
            "picked after saving"
        );
        h.click(&mut tool, 10.5, 10.5);
        assert_eq!(h.scene().objects.len(), 2);
        assert!(
            h.selection.is_empty(),
            "like Place: the copies aren't selected, the saved selection is let go"
        );
        assert!(h.editor.undo().unwrap());
        assert_eq!(h.scene().objects.len(), 1);
    }

    #[test]
    fn shift_wheel_turns_by_quarters_and_esc_drops_the_pick() {
        let store = MemoryPrefabStore::default();
        let mut h = Harness::new();
        let mut tool = tool(&store);
        let shift = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        assert_eq!(tool.wheel(&mut h.cx(), -3.0, shift), Handled::Yes);
        assert_eq!(tool.rotation, 270.0);
        assert_eq!(
            tool.wheel(&mut h.cx(), 3.0, Modifiers::default()),
            Handled::No
        );
        assert_eq!(
            tool.key(&mut h.cx(), ToolKey::Escape),
            Handled::No,
            "nothing picked"
        );
    }

    #[test]
    fn a_stamp_picked_in_the_library_is_picked_even_if_saved_elsewhere() {
        let store = MemoryPrefabStore::default();
        let mut h = Harness::new();
        let mut stamps = tool(&store);
        let id = with_object(&mut h, 2.5, 2.5);
        h.selection.set([id]);
        // Saved behind the tool's back (another tool instance, the MCP server).
        let mut other = tool(&store);
        h.panel_event(
            &mut other,
            PanelEvent::TextDone {
                id: "name".into(),
                text: "Crate".into(),
            },
        );
        let key = store.list().unwrap()[0].key.clone();
        assert!(stamps.takes_prefabs());
        stamps.prefab_picked(&mut h.cx(), &key);
        let (_, picked) = stamps.picked.as_ref().expect("picked");
        assert_eq!(picked.name, "Crate");
        assert!(stamps.preview.is_some());
        stamps.prefab_picked(&mut h.cx(), "ffff");
        assert_eq!(h.status, "That stamp is gone");
    }

    #[test]
    fn without_a_selection_nothing_is_saved() {
        let store = MemoryPrefabStore::default();
        let mut h = Harness::new();
        let mut tool = tool(&store);
        h.panel_event(&mut tool, PanelEvent::Button { id: "save".into() });
        assert!(tool.list.is_empty());
        assert!(h.status.starts_with("Select the objects"), "{}", h.status);
    }

    #[test]
    fn the_panel_leaves_picking_to_the_library() {
        let store = MemoryPrefabStore::default();
        let mut h = Harness::new();
        let mut tool = tool(&store);
        let id = with_object(&mut h, 2.5, 2.5);
        h.selection.set([id]);
        h.panel_event(
            &mut tool,
            PanelEvent::TextDone {
                id: "name".into(),
                text: "Crate".into(),
            },
        );
        let panel = h.panel(&tool);
        assert!(
            !panel
                .widgets
                .iter()
                .any(|w| matches!(w, Widget::List { .. }))
        );
    }

    #[test]
    fn the_turn_works_like_the_place_tools_and_outlasts_picks() {
        let store = MemoryPrefabStore::default();
        let mut h = Harness::new();
        let mut tool = tool(&store);
        let id = with_object(&mut h, 2.5, 2.5);
        h.selection.set([id]);
        h.panel_event(
            &mut tool,
            PanelEvent::Slider {
                id: "turn".into(),
                value: 360.0,
            },
        );
        assert_eq!(tool.rotation, 0.0, "a full turn is none");
        h.panel_event(
            &mut tool,
            PanelEvent::Slider {
                id: "turn".into(),
                value: 45.0,
            },
        );
        h.panel_event(
            &mut tool,
            PanelEvent::TextDone {
                id: "name".into(),
                text: "Crate".into(),
            },
        );
        assert_eq!(tool.rotation, 45.0, "picking keeps the turn");
        assert_eq!(tool.key(&mut h.cx(), ToolKey::Escape), Handled::Yes);
        assert_eq!(tool.rotation, 45.0, "dropping the pick keeps it too");
        h.panel_event(
            &mut tool,
            PanelEvent::Button {
                id: "unturn".into(),
            },
        );
        assert_eq!(tool.rotation, 0.0);
    }

    #[test]
    fn a_colourable_part_is_recoloured_in_the_stored_stamp() {
        let store = MemoryPrefabStore::default();
        let mut h = Harness::new();
        let mut tool = tool(&store);
        let id = with_object(&mut h, 2.5, 2.5);
        h.selection.set([id]);
        h.panel_event(
            &mut tool,
            PanelEvent::TextDone {
                id: "name".into(),
                text: "Crate".into(),
            },
        );
        let pick_part = PanelEvent::ListPick {
            id: "parts".into(),
            index: 0,
        };
        // Not colourable: it isn't chosen, the palette is the host's.
        h.panel_event(&mut tool, pick_part.clone());
        assert_eq!(h.status, "This asset can't be coloured");
        assert_eq!(tool.color_picked(&mut h.cx(), None), Handled::No);

        h.colorable = true;
        h.panel_event(&mut tool, pick_part.clone());
        assert!(tool.color_target(&h.view()).is_some());
        let blue = Color::rgb(0, 0, 200);
        assert_eq!(tool.color_picked(&mut h.cx(), Some(blue)), Handled::Yes);
        let key = store.list().unwrap()[0].key.clone();
        let stored = store.load(&key).unwrap();
        assert_eq!(stored.objects[0].appearance.mask_color, Some(blue));
        let panel = h.panel(&tool);
        assert!(panel.widgets.iter().any(|w| matches!(
            w,
            Widget::Assets { id, items, .. } if id == "parts" && items[0].color == Some(blue)
        )));
        // Clicked again: let go.
        h.panel_event(&mut tool, pick_part);
        assert_eq!(tool.color_picked(&mut h.cx(), None), Handled::No);
    }
}
