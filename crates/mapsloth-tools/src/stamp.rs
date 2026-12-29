//! The Stamp tool: pick a prefab (in the library's Stamps tab), turn it
//! and click to place copies (ADR-0034); a selection brought along from
//! the Select tool is saved as a new one here too (ADR-0139). Recolouring or taking parts out of
//! the picked stamp makes a variant: stamped like the stamp, but the saved
//! stamp stays as it is until the variant is saved as a new one.

use std::sync::Arc;

use mapsloth_application::{
    ports::{AssetImages, AssetLookup, PrefabInfo, PrefabStore},
    prefabs,
    selection::{Element, SelectionColor, colors_of},
    snap,
};
use mapsloth_domain::{color::Color, geometry::Point, id::SceneId, scene::Scene};
use mapsloth_plugin_api::{
    AssetItem, Click, Drops, Handled, Modifiers, Panel, PanelEvent, Picture, PointerEvent, Shape,
    Tool, ToolContext, ToolKey, ToolView, Widget,
};

use crate::{
    putting::{clicked, turned, wheel_turn},
    saving::StampForm,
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
    /// Index into `list` and the loaded prefab, as saved.
    picked: Option<(usize, Scene)>,
    /// The picked prefab changed (recoloured, parts taken out) but not
    /// saved: what is stamped and shown while there is one.
    variant: Option<Scene>,
    /// The name typed for saving the variant as a new prefab.
    variant_name: String,
    /// The part of the stamped prefab a palette colour recolours (index
    /// into `prefabs::parts`).
    part: Option<usize>,
    /// Clockwise turn of new copies, in degrees.
    rotation: f64,
    preview: Option<Preview>,
    click: Option<Click>,
    /// Asking whether to delete the picked stamp: that can't be undone.
    deleting: bool,
    /// Saving the selection as a new stamp.
    form: StampForm,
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

/// Where a stamp at `world` lands: where it is put, snapped to the grid
/// with Ctrl.
fn target(view: &ToolView, world: Point, modifiers: Modifiers) -> Point {
    snap::snap_point_on(
        view.scene.grid.kind,
        world,
        view.placing_snap(modifiers).mode,
    )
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
            variant: None,
            variant_name: String::new(),
            part: None,
            rotation: 0.0,
            preview: None,
            click: None,
            deleting: false,
            form: StampForm::default(),
            cursor: None,
        }
    }

    fn reload(&mut self, cx: &mut ToolContext) {
        match self.store.list() {
            Ok(list) => self.list = list,
            Err(e) => cx.say(format!("Could not read the stamps: {e}")),
        }
        self.picked = None;
        self.variant = None;
        self.part = None;
        self.preview = None;
    }

    fn pick(&mut self, cx: &mut ToolContext, index: usize) {
        let Some(info) = self.list.get(index) else {
            return;
        };
        match self.store.load(&info.key) {
            Ok(prefab) => {
                let verb = if cx.touch { "Tap" } else { "Click" };
                cx.say(format!("{verb} to stamp “{}”", prefab.name));
                self.preview = preview(&prefab, cx.assets, self.images.as_ref());
                self.picked = Some((index, prefab));
                self.variant = None;
                self.part = None;
                // From here on it is about the stamp: a palette colour
                // or Delete no longer means the objects selected before.
                cx.selection.clear();
                cx.selection.set_light(None);
            }
            Err(e) => cx.say(format!("Could not open the stamp: {e}")),
        }
    }

    /// Saves the selection as a stamp and picks it, ready to be placed.
    fn save_selection(&mut self, cx: &mut ToolContext) {
        let Some((key, prefab)) = self.form.save(cx, self.store.as_ref()) else {
            return;
        };
        self.prefab_picked(cx, &key);
        let verb = if cx.touch { "tap" } else { "click" };
        cx.say(format!(
            "Saved stamp “{}” – {verb} the map to place it",
            prefab.name
        ));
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
                if let Some(variant) = self.variant.as_mut() {
                    variant.name = name.to_string();
                }
                cx.say(format!("Renamed “{old}” to “{name}”"));
            }
            Err(e) => cx.say(format!("Could not save the stamp: {e}")),
        }
    }

    fn delete(&mut self, cx: &mut ToolContext) {
        let Some((index, _)) = self.picked.take() else {
            return;
        };
        self.deleting = false;
        self.variant = None;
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

    /// What is stamped: the variant, else the picked prefab.
    fn stamped(&self) -> Option<&Scene> {
        self.variant
            .as_ref()
            .or(self.picked.as_ref().map(|(_, p)| p))
    }

    /// Makes `changed` what is stamped: the variant, or none if it is the
    /// saved prefab again.
    fn set_stamped(&mut self, cx: &mut ToolContext, changed: Scene) {
        self.preview = preview(&changed, cx.assets, self.images.as_ref());
        let saved = self.picked.as_ref().map(|(_, p)| p);
        self.variant = (saved != Some(&changed)).then_some(changed);
    }

    /// Takes part `index` (an asset, or after them the lights) out of
    /// what is stamped: a variant, the saved prefab stays.
    fn remove_part(&mut self, cx: &mut ToolContext, index: usize) {
        let Some(mut prefab) = self.stamped().cloned() else {
            return;
        };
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
        self.set_stamped(cx, prefab);
        self.part = None;
        cx.say(format!(
            "Took {what} out – stamping a variant, the saved stamp stays"
        ));
    }

    /// Clicking part `index` of what is stamped chooses it for the next
    /// palette colour (again: lets it go); only colourable assets.
    fn choose_part(&mut self, cx: &mut ToolContext, index: usize) {
        let Some(prefab) = self.stamped() else {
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

    /// Gives every copy of the chosen part's asset `color` (`None`: its
    /// own colours): a variant, the saved prefab stays.
    fn recolor_part(&mut self, cx: &mut ToolContext, color: Option<Color>) -> Handled {
        let (Some(index), Some(prefab)) = (self.part, self.stamped()) else {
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
        self.set_stamped(cx, prefab);
        cx.say(if self.variant.is_some() {
            "Recoloured – stamping a variant, the saved stamp stays"
        } else {
            "Back to the saved stamp"
        });
        Handled::Yes
    }

    /// Saves the variant as a new prefab (the one it came from stays) and
    /// picks it.
    fn save_variant(&mut self, cx: &mut ToolContext) {
        let (Some(variant), Some((_, saved))) = (&self.variant, &self.picked) else {
            return;
        };
        let typed = self.variant_name.trim();
        let name = if typed.is_empty() {
            format!("{} variant", saved.name)
        } else {
            typed.to_string()
        };
        let mut prefab = variant.clone();
        prefab.id = SceneId(cx.ids.next_id());
        prefab.name = name.clone();
        match self.store.save(&prefab) {
            Ok(key) => {
                self.reload(cx);
                if let Some(index) = self.list.iter().position(|p| p.key == key) {
                    self.pick(cx, index);
                }
                self.variant_name.clear();
                cx.say(format!("Saved the variant as stamp “{name}”"));
            }
            Err(e) => cx.say(format!("Could not save the stamp: {e}")),
        }
    }

    /// Saves the variant over the prefab it came from (same id and name).
    fn overwrite(&mut self, cx: &mut ToolContext) {
        let (Some(variant), Some((index, saved))) = (&self.variant, &self.picked) else {
            return;
        };
        let mut prefab = variant.clone();
        prefab.id = saved.id;
        prefab.name = saved.name.clone();
        let index = *index;
        match self.store.save(&prefab) {
            Ok(_) => {
                cx.say(format!("Saved the variant over stamp “{}”", prefab.name));
                self.picked = Some((index, prefab));
                self.variant = None;
            }
            Err(e) => cx.say(format!("Could not save the stamp: {e}")),
        }
    }

    /// Drops the variant: the saved prefab is stamped again.
    fn revert(&mut self, cx: &mut ToolContext) {
        if self.variant.take().is_none() {
            return;
        }
        self.part = None;
        if let Some((_, saved)) = &self.picked {
            self.preview = preview(saved, cx.assets, self.images.as_ref());
            cx.say(format!("Back to the saved stamp “{}”", saved.name));
        }
    }

    fn turn(&mut self, cx: &mut ToolContext, degrees: f64) {
        self.rotation = turned(self.rotation, degrees);
        cx.say(format!("Stamps turned {:.0}°", self.rotation));
    }

    fn place(&mut self, cx: &mut ToolContext, event: &PointerEvent) {
        let at = target(&cx.view(), event.world, event.modifiers);
        let Some(prefab) = self.stamped() else {
            cx.say("Pick a stamp in the library's Stamps tab first");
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
                let undo = if cx.touch { "Undo" } else { "Ctrl+Z" };
                format!("Stamped “{}” – {undo} takes it back", prefab.name)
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
        "Pick a stamp in the library's Stamps tab, then click the map to place a copy where you click (Ctrl: snapped to the grid). Shift + wheel turns it by 90°, Alt + wheel freely. Recolouring or taking out its assets makes a variant, which can be saved as a new stamp. For a new stamp, select objects with the Select tool, then come back here to save them."
    }
    fn touch_hint(&self) -> &str {
        "Pick a stamp in the Library's Stamps tab, then tap the map to place a copy where you tap. The Turn slider turns it. Recolouring or taking out its assets makes a variant, which can be saved as a new stamp. For a new stamp, select objects with the Select tool, then come back here to save them."
    }

    // The selection waits here to be saved as a stamp, with its light.
    fn keeps_objects(&self) -> bool {
        true
    }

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
        if std::mem::take(&mut self.deleting) {
            return Handled::Yes;
        }
        self.picked = None;
        self.variant = None;
        self.part = None;
        self.preview = None;
        cx.say("No stamp picked");
        Handled::Yes
    }

    fn wheel(&mut self, cx: &mut ToolContext, delta: f64, modifiers: Modifiers) -> Handled {
        match wheel_turn(delta, modifiers) {
            Some(degrees) => {
                self.turn(cx, degrees);
                Handled::Yes
            }
            None => Handled::No,
        }
    }

    fn pointer(&mut self, cx: &mut ToolContext, event: &PointerEvent) {
        self.cursor = Some((event.world, event.modifiers));
        if clicked(&mut self.click, event) {
            self.place(cx, event);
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
        self.deleting = false;
        match self.list.iter().position(|p| p.key == key) {
            Some(index) => self.pick(cx, index),
            None => cx.say("That stamp is gone"),
        }
    }

    fn picked_prefab(&self) -> Option<&str> {
        let (index, _) = self.picked.as_ref()?;
        self.list.get(*index).map(|p| p.key.as_str())
    }

    fn color_target(&self, _view: &ToolView) -> Option<String> {
        self.part
            .map(|_| "A colour recolours the chosen asset in the stamp".into())
    }

    fn color_shown(&self, view: &ToolView) -> Option<SelectionColor> {
        let prefab = self.stamped()?;
        let (hash, _) = prefabs::parts(prefab).into_iter().nth(self.part?)?;
        let copies = prefab.objects.iter().filter(|o| o.asset == hash);
        Some(colors_of(copies, view.assets))
    }

    fn color_picked(&mut self, cx: &mut ToolContext, color: Option<Color>) -> Handled {
        self.recolor_part(cx, color)
    }

    fn panel(&self, view: &ToolView) -> Panel {
        let picked = self.picked.as_ref().map(|(i, _)| *i);
        let mut widgets = Vec::new();
        let saves = !view.selection.ids().is_empty();
        if saves {
            widgets.extend(self.form.widgets(
                "A selected light comes along. The new stamp is picked, ready to be placed.",
            ));
        }
        if self.picked.is_none() && !saves {
            widgets.push(Widget::Hint(if self.list.is_empty() {
                "No stamps yet: select objects with the Select tool, then come back here to save them as one."
                    .into()
            } else {
                "Pick a stamp in the library's Stamps tab.".into()
            }));
        }
        if let Some(p) = &self.preview {
            widgets.push(Widget::Image {
                picture: p.picture.clone(),
                rotation: self.rotation,
            });
        }
        if let (Some((_, saved)), Some(prefab)) = (&self.picked, self.stamped()) {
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
                    value: saved.name.clone(),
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
                    view.says("Click a colourable asset, then a palette colour to recolour it. Changes make a variant: the saved stamp stays.", "Tap a colourable asset, then a palette colour to recolour it. Changes make a variant: the saved stamp stays.")
                        .into(),
                ),
            ]);
            if self.variant.is_some() {
                widgets.extend([
                    Widget::Caption("Variant (not saved)".into()),
                    Widget::TextField {
                        id: "variant-name".into(),
                        label: String::new(),
                        value: self.variant_name.clone(),
                        placeholder: format!("{} variant", saved.name),
                        multiline: false,
                    },
                    Widget::Button {
                        id: "save-variant".into(),
                        label: "Save as a new stamp".into(),
                        enabled: true,
                    },
                    Widget::Button {
                        id: "overwrite".into(),
                        label: format!("Save over “{}”", saved.name),
                        enabled: true,
                    },
                    Widget::Button {
                        id: "revert".into(),
                        label: "Back to the saved stamp".into(),
                        enabled: true,
                    },
                ]);
            }
        }
        widgets.extend([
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
                    "The Turn slider turns the stamp.",
                )
                .into(),
            ),
            Widget::Button {
                id: "unturn".into(),
                label: "Don't turn".into(),
                enabled: self.rotation != 0.0,
            },
        ]);
        let button = |id: &str, label: &str, enabled| Widget::Button {
            id: id.into(),
            label: label.into(),
            enabled,
        };
        match picked
            .and_then(|i| self.list.get(i))
            .filter(|_| self.deleting)
        {
            Some(info) => widgets.extend([
                Widget::Hint(format!(
                    "Delete “{}” for good? What you stamped with it stays on your maps.",
                    info.name
                )),
                button("delete-yes", "Delete it", true),
                button("delete-no", "Keep it", true),
            ]),
            None => widgets.push(button("delete", "Delete stamp…", picked.is_some())),
        }
        Panel::new(widgets)
    }

    fn panel_event(&mut self, cx: &mut ToolContext, event: &PanelEvent) {
        if self.form.event(event) {
            return self.save_selection(cx);
        }
        match event {
            PanelEvent::TextDone { id, text } if id == "rename" => self.rename(cx, text),
            // Saved by its button only: leaving the field is no wish to.
            PanelEvent::Text { id, text } | PanelEvent::TextDone { id, text }
                if id == "variant-name" =>
            {
                self.variant_name = text.clone();
            }
            PanelEvent::Button { id } => match id.as_str() {
                "unturn" => self.rotation = 0.0,
                "delete" => self.deleting = self.picked.is_some(),
                "delete-yes" => self.delete(cx),
                "delete-no" => self.deleting = false,
                "save-variant" => self.save_variant(cx),
                "revert" => self.revert(cx),
                "overwrite" => self.overwrite(cx),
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
        id::{LayerId, LightId, ObjectId},
        scene::ContentHash,
    };

    use super::*;
    use crate::{SelectTool, testing::Harness};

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

    /// Saves the selection as stamp `name` with the Select tool.
    fn save(h: &mut Harness, store: &MemoryPrefabStore, name: &str) -> String {
        let mut select = SelectTool::saving_stamps_in(Arc::new(store.clone()));
        h.panel_event(
            &mut select,
            PanelEvent::TextDone {
                id: "stamp-name".into(),
                text: name.into(),
            },
        );
        assert!(store.list().unwrap().iter().all(|p| p.name != name));
        h.panel_event(
            &mut select,
            PanelEvent::Button {
                id: "stamp-save".into(),
            },
        );
        let list = store.list().unwrap();
        list.into_iter()
            .find(|p| p.name == name)
            .expect("saved")
            .key
    }

    /// Saves the selection as stamp `name` and picks it, as in the library.
    fn save_and_pick(h: &mut Harness, store: &MemoryPrefabStore, tool: &mut StampTool, name: &str) {
        let key = save(h, store, name);
        tool.prefab_picked(&mut h.cx(), &key);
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
        save_and_pick(&mut h, &store, &mut tool, "Crate");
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
    fn deleting_a_stamp_asks_first() {
        let store = MemoryPrefabStore::default();
        let mut h = Harness::new();
        let mut tool = tool(&store);
        let id = with_object(&mut h, 2.5, 2.5);
        h.selection.set([id]);
        save_and_pick(&mut h, &store, &mut tool, "Crate");
        let press = |h: &mut Harness, tool: &mut StampTool, id: &str| {
            h.panel_event(tool, PanelEvent::Button { id: id.into() });
        };
        press(&mut h, &mut tool, "delete");
        assert_eq!(tool.list.len(), 1, "asks");
        press(&mut h, &mut tool, "delete-no");
        assert!(!tool.deleting && tool.picked.is_some());
        press(&mut h, &mut tool, "delete");
        tool.key(&mut h.cx(), ToolKey::Escape);
        assert!(!tool.deleting && tool.picked.is_some(), "Esc keeps it too");
        press(&mut h, &mut tool, "delete");
        press(&mut h, &mut tool, "delete-yes");
        assert!(tool.list.is_empty() && tool.picked.is_none());
    }

    #[test]
    fn a_selection_brought_along_is_saved_and_picked_here() {
        let store = MemoryPrefabStore::default();
        let mut h = Harness::new();
        let mut tool = tool(&store);
        assert!(tool.keeps_objects(), "switching here keeps the selection");
        assert!(tool.keeps(Element::Light(LightId(1))));
        let offers = |tool: &StampTool, h: &Harness| {
            let is_save = |w: &Widget| matches!(w, Widget::Button { id, .. } if id == "stamp-save");
            h.panel(tool).widgets.iter().any(is_save)
        };
        assert!(!offers(&tool, &h), "nothing selected, nothing to save");
        let id = with_object(&mut h, 2.5, 2.5);
        h.selection.set([id]);
        assert!(offers(&tool, &h));
        h.panel_event(
            &mut tool,
            PanelEvent::Text {
                id: "stamp-name".into(),
                text: "Crate".into(),
            },
        );
        h.panel_event(
            &mut tool,
            PanelEvent::Button {
                id: "stamp-save".into(),
            },
        );
        assert_eq!(h.status, "Saved stamp “Crate” – click the map to place it");
        let (_, picked) = tool.picked.as_ref().expect("picked at once");
        assert_eq!(picked.name, "Crate");
        assert!(h.selection.ids().is_empty(), "it is about the stamp now");
        assert!(!offers(&tool, &h));
    }

    #[test]
    fn the_selection_becomes_a_prefab_that_stamps_in_one_step() {
        let store = MemoryPrefabStore::default();
        let mut h = Harness::new();
        let mut tool = tool(&store);
        let id = with_object(&mut h, 2.5, 2.5);
        h.selection.set([id]);
        save_and_pick(&mut h, &store, &mut tool, "Crate");
        assert_eq!(tool.list.len(), 1);
        assert!(
            tool.picked_prefab().is_some() && tool.preview.is_some(),
            "picked in the library"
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
        // Saved behind the tool's back (the Select tool, the MCP server).
        save(&mut h, &store, "Crate");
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
    fn the_panel_leaves_picking_to_the_library() {
        let store = MemoryPrefabStore::default();
        let mut h = Harness::new();
        let mut tool = tool(&store);
        let id = with_object(&mut h, 2.5, 2.5);
        h.selection.set([id]);
        save_and_pick(&mut h, &store, &mut tool, "Crate");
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
        save_and_pick(&mut h, &store, &mut tool, "Crate");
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
    fn changes_make_a_variant_that_is_saved_as_a_new_stamp() {
        let store = MemoryPrefabStore::default();
        let mut h = Harness::new();
        let mut tool = tool(&store);
        let first = with_object(&mut h, 2.5, 2.5);
        let asset = ContentHash::parse(&format!("sha256-{}", "b".repeat(64))).unwrap();
        let second = place_object(
            &mut h.editor,
            &mut h.ids,
            LayerId(1),
            asset,
            Transform::at(Point::new(3.5, 2.5)),
            Default::default(),
        )
        .unwrap();
        h.selection.set([first, second]);
        save_and_pick(&mut h, &store, &mut tool, "Crates");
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
        h.panel_event(
            &mut tool,
            PanelEvent::Remove {
                id: "parts".into(),
                index: 1,
            },
        );
        let saved = |store: &MemoryPrefabStore| {
            let key = store.list().unwrap()[0].key.clone();
            store.load(&key).unwrap()
        };
        let original = saved(&store);
        assert_eq!(original.objects.len(), 2, "the saved stamp stays");
        assert_eq!(original.objects[0].appearance.mask_color, None);
        assert!(tool.panel(&h.view()).widgets.iter().any(|w| matches!(
            w,
            Widget::Assets { id, items, .. }
                if id == "parts" && items.len() == 1 && items[0].color == Some(blue)
        )));

        // Stamped as the variant.
        h.selection.clear();
        h.click(&mut tool, 10.5, 10.5);
        let objects = &h.scene().objects;
        assert_eq!(objects.len(), 3, "two to start with, one stamped");
        assert_eq!(objects[2].appearance.mask_color, Some(blue));

        // Back to the saved stamp, then the variant again, saved as new.
        h.panel_event(
            &mut tool,
            PanelEvent::Button {
                id: "revert".into(),
            },
        );
        assert!(tool.variant.is_none());
        assert_eq!(tool.stamped().unwrap().objects.len(), 2);
        h.panel_event(&mut tool, pick_part);
        assert_eq!(tool.color_picked(&mut h.cx(), Some(blue)), Handled::Yes);
        h.panel_event(
            &mut tool,
            PanelEvent::Button {
                id: "save-variant".into(),
            },
        );
        let list = store.list().unwrap();
        let names: Vec<&str> = list.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Crates", "Crates variant"]);
        let (_, picked) = tool.picked.as_ref().expect("the new stamp is picked");
        assert_eq!(picked.name, "Crates variant");
        assert_eq!(picked.objects[0].appearance.mask_color, Some(blue));
        assert!(tool.variant.is_none());
        assert_eq!(saved(&store).objects[0].appearance.mask_color, None);

        // A variant saved over its stamp: same stamp, changed.
        h.panel_event(
            &mut tool,
            PanelEvent::Remove {
                id: "parts".into(),
                index: 1,
            },
        );
        h.panel_event(
            &mut tool,
            PanelEvent::Button {
                id: "overwrite".into(),
            },
        );
        let list = store.list().unwrap();
        assert_eq!(list.len(), 2, "no new stamp");
        let over = store.load(&list[1].key).unwrap();
        assert_eq!(over.name, "Crates variant");
        assert_eq!(over.objects.len(), 1);
        assert!(tool.variant.is_none());
        assert_eq!(tool.picked.as_ref().unwrap().1, over);
    }
}
