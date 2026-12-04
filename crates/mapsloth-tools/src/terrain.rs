//! The Terrain tool: paint the terrain's texture slots with a soft brush
//! (ADR-0028), or paint sheets on a layer (ADR-0056): the same slots of
//! textures or plain colours, above the layer's floors and, in the layer's
//! object order, under all its objects or right above a chosen one;
//! transparent where nothing is painted. The eraser makes it transparent
//! (levels below show through); Shift does the other mode for one drag,
//! like in every brush. A level's terrain or a sheet can be removed as a
//! whole. A drag is one undo step.

use mapsloth_application::{
    levels,
    ports::AssetLookup,
    terrain::{self, Brush},
};
use mapsloth_domain::{
    color::Color,
    geometry::Point,
    id::{LayerId, PaintId, SceneId},
    scene::{ContentHash, Scene},
    terrain::{MAX_SLOTS, Surface},
};
use mapsloth_plugin_api::{
    AssetItem, Cursor, Drops, Handled, Panel, PanelEvent, PointerEvent, PointerPhase, Shape, Style,
    Tool, ToolContext, ToolKey, ToolSettings, ToolView, Widget,
};

use crate::brush::{self, BrushSize};

/// Range of the brush strength: how much one stroke covers.
const STRENGTH: (f64, f64) = (0.05, 1.0);

/// Paints terrain.
#[derive(Debug)]
pub struct TerrainTool {
    size: BrushSize,
    /// The slot painted.
    slot: usize,
    /// How much one stroke covers, within [`STRENGTH`].
    strength: f64,
    /// How much of the brush radius is fully covered (0..=1).
    hardness: f64,
    /// Erases to transparency instead of painting a slot.
    erase: bool,
    /// The stroke in progress and its last dab.
    stroke: Option<(Point, terrain::Stroke)>,
    /// What is painted and the map it was chosen in (`None`, another map
    /// or gone: the ground terrain).
    target: Option<(SceneId, Target)>,
}

/// What the tool paints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    /// The level's terrain.
    Ground,
    /// The layer's sheet under all its objects (made on first use).
    Under(LayerId),
    /// A paint sheet.
    Sheet(PaintId),
}

impl Default for TerrainTool {
    fn default() -> Self {
        Self {
            size: BrushSize::default(),
            slot: 0,
            strength: 1.0,
            hardness: terrain::HARDNESS,
            erase: false,
            stroke: None,
            target: None,
        }
    }
}

impl TerrainTool {
    /// What the tool paints in `scene` (the ground if the choice is gone).
    fn target(&self, scene: &Scene) -> Target {
        match self.target {
            Some((map, Target::Under(l))) if map == scene.id && scene.layer(l).is_some() => {
                Target::Under(l)
            }
            Some((map, Target::Sheet(p))) if map == scene.id && scene.paint(p).is_some() => {
                Target::Sheet(p)
            }
            _ => Target::Ground,
        }
    }

    /// The splat map painted, if it exists yet.
    fn surface(&self, scene: &Scene) -> Option<Surface> {
        match self.target(scene) {
            Target::Ground => Some(Surface::Ground),
            Target::Under(layer) => scene
                .paints_on(layer)
                .find(|p| p.above.is_none())
                .map(|p| Surface::Paint(p.id)),
            Target::Sheet(id) => Some(Surface::Paint(id)),
        }
    }

    /// The splat map painted, making the layer's sheet if needed.
    fn surface_to_edit(&self, cx: &mut ToolContext) -> Result<Surface, String> {
        match self.target(cx.scene()) {
            Target::Ground => Ok(Surface::Ground),
            Target::Under(layer) => terrain::sheet(cx.editor, cx.ids, layer, None)
                .map(Surface::Paint)
                .map_err(|e| e.to_string()),
            Target::Sheet(id) => Ok(Surface::Paint(id)),
        }
    }

    /// Runs `f` on the splat map painted as one undo step (with the sheet
    /// it may make).
    fn edit(
        &self,
        cx: &mut ToolContext,
        label: &'static str,
        f: impl FnOnce(&mut ToolContext, Surface) -> Result<String, String>,
    ) {
        cx.editor.begin_transaction(label);
        let result = self.surface_to_edit(cx).and_then(|surface| f(cx, surface));
        let message = match result {
            Ok(message) => {
                cx.editor.commit_transaction();
                message
            }
            Err(e) => {
                let _ = cx.editor.rollback_transaction();
                e
            }
        };
        cx.say(message);
    }

    /// A stroke of the tool's brush on `surface`.
    fn stroke(&self, surface: Surface, erase: bool) -> terrain::Stroke {
        terrain::Stroke::new(
            surface,
            Brush {
                center: Point::default(),
                radius: self.size.radius,
                slot: self.slot,
                strength: self.strength,
                erase,
                spare: 0,
                hardness: self.hardness,
            },
        )
    }

    fn dab(cx: &mut ToolContext, stroke: &mut terrain::Stroke, at: Point) {
        if let Err(e) = stroke.dab(cx.editor, at) {
            cx.say(format!("Could not paint: {e}"));
        }
    }

    fn assign(&mut self, cx: &mut ToolContext, slot: usize, asset: ContentHash) {
        self.edit(cx, "terrain texture", |cx, surface| {
            terrain::set_slot(cx.editor, surface, slot, Some(asset))
                .map(|()| {
                    format!(
                        "Slot {} uses the asset – drag on the map to paint it",
                        slot + 1
                    )
                })
                .map_err(|e| format!("Could not set the terrain texture: {e}"))
        });
        self.slot = slot.min(slot_count(cx.scene(), self.surface(cx.scene())) - 1);
    }

    /// The entries of the Paint on menu: the ground, then per layer (top
    /// first) its sheet under its objects and its sheets above objects.
    fn entries(scene: &Scene, assets: &dyn AssetLookup) -> Vec<(String, Target)> {
        let mut out = vec![(
            "Ground terrain (below all layers)".to_string(),
            Target::Ground,
        )];
        for layer in scene.layers.iter().rev() {
            out.push((
                format!("“{}”: under its objects", layer.name),
                Target::Under(layer.id),
            ));
            for (_, p) in terrain::sheets_all(scene, layer.id) {
                let Some(object) = p.above.and_then(|a| scene.object(a)) else {
                    continue;
                };
                let name = assets.name(&object.asset);
                let name = if name.is_empty() {
                    "an object".to_string()
                } else {
                    format!("“{name}”")
                };
                out.push((
                    format!("“{}”: above {name}", layer.name),
                    Target::Sheet(p.id),
                ));
            }
        }
        out
    }
}

/// How many slots `surface` has (one before anything is painted).
fn slot_count(scene: &Scene, surface: Option<Surface>) -> usize {
    surface
        .and_then(|s| scene.surface(s))
        .map_or(1, |t| t.slot_count())
}

impl Tool for TerrainTool {
    fn id(&self) -> &str {
        "mapsloth.terrain"
    }

    fn name(&self) -> &str {
        "Terrain"
    }

    fn shortcut(&self) -> Option<char> {
        Some('8')
    }

    fn group(&self) -> &str {
        "ground"
    }

    fn asset_category(&self) -> &str {
        "terrain"
    }

    fn icon(&self) -> &str {
        "M18 3l3 3-9 9-3-3zM9 12c-3 0-5 2-5 5 0 2-1 3-1 4 4 0 9-1 9-6"
    }

    fn hint(&self) -> &str {
        "Drag to paint the chosen slot, or erase in Erase mode (Shift: the other one), on the ground terrain or the paint sheet chosen under Paint on (a sheet lies over a layer's floors, under its objects or right above one of them). Click an asset to put it into the chosen slot. [ and ] change the brush size."
    }

    fn cursor(&self) -> Cursor {
        Cursor::Crosshair
    }

    fn is_brush(&self) -> bool {
        true
    }

    // An object selected beforehand is what a new sheet goes above.
    fn keeps_objects(&self) -> bool {
        true
    }

    fn deactivate(&mut self, cx: &mut ToolContext) {
        if self.stroke.take().is_some() {
            cx.editor.commit_transaction();
        }
        self.size.cursor = None;
    }

    fn key(&mut self, cx: &mut ToolContext, key: ToolKey) -> Handled {
        if key == ToolKey::Escape && self.stroke.take().is_some() {
            let message = match cx.editor.rollback_transaction() {
                Ok(()) => "Cancelled".to_string(),
                Err(e) => format!("Could not cancel: {e}"),
            };
            cx.say(message);
            return Handled::Yes;
        }
        self.size.key(key)
    }

    fn pointer(&mut self, cx: &mut ToolContext, event: &PointerEvent) {
        self.size.cursor = Some(event.world);
        match event.phase {
            PointerPhase::Press => {
                // Shift does the other mode for this drag.
                let erase = self.erase != event.modifiers.shift;
                cx.editor.begin_transaction(if erase {
                    "erase terrain"
                } else {
                    "paint terrain"
                });
                // A layer's sheet is made with the first stroke (same undo step).
                let surface = match self.surface_to_edit(cx) {
                    Ok(s) => s,
                    Err(e) => {
                        let _ = cx.editor.rollback_transaction();
                        cx.say(e);
                        return;
                    }
                };
                if !erase && self.slot >= slot_count(cx.scene(), Some(surface)) {
                    let _ = cx.editor.rollback_transaction();
                    cx.say("Drop a texture on New slot first, or pick a slot to paint with");
                    return;
                }
                let mut stroke = self.stroke(surface, erase);
                Self::dab(cx, &mut stroke, event.world);
                self.stroke = Some((event.world, stroke));
            }
            PointerPhase::Drag => {
                if let Some((last, mut stroke)) = self.stroke.take() {
                    // Dabs close together: within a stroke they don't add up.
                    let spacing = (self.size.radius * 0.1).max(0.02);
                    for p in brush::along(last, event.world, spacing) {
                        Self::dab(cx, &mut stroke, p);
                    }
                    self.stroke = Some((event.world, stroke));
                }
            }
            PointerPhase::Release => {
                if let Some((_, stroke)) = self.stroke.take() {
                    let erase = stroke.erases();
                    cx.editor.commit_transaction();
                    cx.say(if erase {
                        "Erased terrain"
                    } else {
                        "Painted terrain – Shift-drag erases"
                    });
                }
            }
            PointerPhase::Hover => {}
        }
    }

    fn overlay(&self, view: &ToolView) -> Vec<Shape> {
        let mut shapes = vec![self.size.outline(view)];
        // The object a chosen sheet lies on.
        if let Target::Sheet(id) = self.target(view.scene)
            && let Some(object) = view
                .scene
                .paint(id)
                .and_then(|p| p.above)
                .and_then(|a| view.scene.object(a))
        {
            shapes.push(Shape::Line {
                points: object.outline(view.assets.base_size(&object.asset)),
                closed: true,
                style: Style::Highlight,
            });
        }
        shapes
    }

    // A palette colour paints the chosen slot (or a new one) plainly.
    fn color_picked(&mut self, cx: &mut ToolContext, color: Option<Color>) -> Handled {
        let Some(color) = color else {
            return Handled::Yes;
        };
        let slot = self
            .slot
            .min(slot_count(cx.scene(), self.surface(cx.scene())));
        self.edit(cx, "terrain colour", |cx, surface| {
            terrain::set_slot_color(cx.editor, surface, slot, color)
                .map(|()| {
                    format!(
                        "Slot {} is plain {} – drag on the map to paint it",
                        slot + 1,
                        color.to_hex()
                    )
                })
                .map_err(|e| format!("Could not set the colour: {e}"))
        });
        self.slot = slot;
        self.erase = false;
        Handled::Yes
    }

    // Like the Fill, Wall and Path tools: a clicked asset goes into the
    // chosen slot (New slot: a new one).
    fn asset_picked(&mut self, cx: &mut ToolContext, asset: &ContentHash) -> Handled {
        let slot = self
            .slot
            .min(slot_count(cx.scene(), self.surface(cx.scene())));
        self.assign(cx, slot, asset.clone());
        self.erase = false;
        Handled::Yes
    }

    fn color_target(&self, view: &ToolView) -> Option<String> {
        let count = slot_count(view.scene, self.surface(view.scene));
        Some(if self.slot >= count {
            "A colour adds a plain colour slot".into()
        } else {
            format!("A colour makes slot {} plain", self.slot + 1)
        })
    }

    fn panel(&self, view: &ToolView) -> Panel {
        let surface = self.surface(view.scene);
        let target = self.target(view.scene);
        let ground = target == Target::Ground;
        let (slots, colors): (Vec<Option<ContentHash>>, Vec<Option<Color>>) = surface
            .and_then(|s| view.scene.surface(s))
            .map_or((vec![None], vec![None]), |t| {
                (t.slots.clone(), t.colors.clone())
            });
        let count = slots.len();
        let mut items: Vec<AssetItem> = slots
            .into_iter()
            .zip(colors)
            .enumerate()
            .map(|(i, (asset, color))| {
                let base = if i == 0 && ground { " · base" } else { "" };
                // A slot without a texture shows its plain colour.
                let plain = color.filter(|_| asset.is_none());
                AssetItem {
                    asset,
                    caption: match plain {
                        Some(c) => format!("Slot {}{base} · {}", i + 1, c.to_hex()),
                        None => format!("Slot {}{base}", i + 1),
                    },
                    empty: if plain.is_some() {
                        "Plain colour".into()
                    } else {
                        "Empty – drop a texture or pick a colour".into()
                    },
                    selected: i == self.slot,
                    color: plain,
                    adds: false,
                }
            })
            .collect();
        // One more entry that adds a slot.
        if count < MAX_SLOTS {
            items.push(AssetItem {
                asset: None,
                caption: "New slot".into(),
                empty: "Drop a texture here".into(),
                selected: self.slot >= count,
                color: None,
                adds: true,
            });
        }
        // Paint on: the ground terrain, or a sheet on a layer (top layer
        // first, like the Layers list).
        let entries = Self::entries(view.scene, view.assets);
        let chosen = entries.iter().position(|(_, t)| *t == target).unwrap_or(0);
        let (removed, remove_label) = if ground {
            (
                "× removes a slot (its paint goes to the base).",
                "Remove all terrain on this level",
            )
        } else {
            (
                "× removes a slot and what it painted.",
                "Remove this paint sheet",
            )
        };
        let one_object = match view.selection.ids() {
            [id] => view.scene.object(*id),
            _ => None,
        };
        Panel::new(vec![
                Widget::Caption("Paint on".into()),
                Widget::Menu {
                    id: "surface".into(),
                    options: entries.into_iter().map(|(name, _)| name).collect(),
                    selected: chosen,
                },
                Widget::Hint(
                    if ground {
                        "The ground lies below every layer. A paint sheet lies over its layer's floors and the layers below; under all the layer's objects, or right above one of them (over it, under the ones above it)."
                    } else {
                        "Where nothing is painted the sheet is transparent. Up and Down move it past one object of its layer."
                    }
                    .into(),
                ),
                Widget::Button {
                    id: "new-sheet".into(),
                    label: "New sheet above selection".into(),
                    enabled: one_object.is_some(),
                },
                Widget::Button {
                    id: "sheet-up".into(),
                    label: "Up one object".into(),
                    enabled: surface.is_some() && !ground,
                },
                Widget::Button {
                    id: "sheet-down".into(),
                    label: "Down one object".into(),
                    enabled: matches!(target, Target::Sheet(_)),
                },
                Widget::Caption("Slots: click to paint with one".into()),
                Widget::Hint(format!(
                    "Click an asset to put it into the chosen slot (New slot: adds one), or drop it on a slot; a palette colour paints the chosen slot in plain colour. {removed}"
                )),
                Widget::Assets {
                    id: "slots".into(),
                    items,
                    empty: String::new(),
                    removable: true,
                    drops: Drops::Items,
                },
                Widget::Button {
                    id: "use".into(),
                    label: "Use picked asset for the slot".into(),
                    enabled: view.picked_asset.is_some(),
                },
                Widget::Menu {
                    id: "mode".into(),
                    options: vec![
                        "Paint the chosen slot".into(),
                        "Erase (transparent)".into(),
                    ],
                    selected: usize::from(self.erase),
                },
                Widget::Hint("Shift-drag does the other mode.".into()),
                Widget::Slider {
                    id: "hardness".into(),
                    label: format!("Hardness: {:.0} % (soft edge outside)", self.hardness * 100.0),
                    min: 0.0,
                    max: 1.0,
                    value: self.hardness,
                },
                Widget::Slider {
                    id: "strength".into(),
                    label: format!("Strength: {:.0} % per stroke", self.strength * 100.0),
                    min: STRENGTH.0,
                    max: STRENGTH.1,
                    value: self.strength,
                },
                self.size.slider(view),
                Widget::Hint(
                    "Erased or removed terrain is transparent: on upper levels the levels below show through in VTTs."
                        .into(),
                ),
                Widget::Button {
                    id: "remove".into(),
                    label: remove_label.into(),
                    enabled: surface.and_then(|s| view.scene.surface(s)).is_some(),
                },
        ])
    }

    fn panel_event(&mut self, cx: &mut ToolContext, event: &PanelEvent) {
        let surface = self.surface(cx.scene());
        let map = cx.scene().id;
        match event {
            PanelEvent::Menu { id, index } if id == "surface" => {
                let entries = Self::entries(cx.scene(), cx.assets);
                if let Some((name, target)) = entries.get(*index) {
                    self.target = Some((map, *target));
                    self.slot = 0;
                    cx.say(format!("Painting on {name}"));
                }
            }
            PanelEvent::Button { id } if id == "new-sheet" => {
                let object = match cx.selection.ids() {
                    [id] => cx.scene().object(*id).map(|o| (o.id, o.layer)),
                    _ => None,
                };
                let Some((object, layer)) = object else {
                    cx.say("Select one object first (Select tool), then come back");
                    return;
                };
                match terrain::sheet(cx.editor, cx.ids, layer, Some(object)) {
                    Ok(sheet) => {
                        self.target = Some((map, Target::Sheet(sheet)));
                        self.slot = 0;
                        cx.say("New sheet above the selected object – pick a colour or texture, then paint");
                    }
                    Err(e) => cx.say(format!("Could not make the sheet: {e}")),
                }
            }
            PanelEvent::Button { id } if id == "sheet-up" || id == "sheet-down" => {
                let Some(Surface::Paint(sheet)) = surface else {
                    return;
                };
                let message = match terrain::move_sheet(cx.editor, sheet, id == "sheet-up") {
                    Ok(true) => {
                        // It may not be the layer's bottom sheet any more.
                        self.target = Some((map, Target::Sheet(sheet)));
                        "Moved the sheet"
                    }
                    Ok(false) => "The sheet is at the end of its layer already",
                    Err(_) => "Could not move the sheet",
                };
                cx.say(message);
            }
            PanelEvent::ListPick { id, index } if id == "slots" && *index < MAX_SLOTS => {
                self.slot = *index;
                self.erase = false;
            }
            PanelEvent::Remove { id, index } if id == "slots" => {
                let count = slot_count(cx.scene(), surface);
                let Some(surface) = surface.filter(|_| *index < count) else {
                    return;
                };
                let message = match terrain::remove_slot(cx.editor, surface, *index) {
                    Ok(()) => {
                        if self.slot >= *index && self.slot > 0 {
                            self.slot -= 1;
                        }
                        match surface {
                            Surface::Ground => {
                                format!("Removed slot {} – its paint went to the base", index + 1)
                            }
                            Surface::Paint(_) => {
                                format!("Removed slot {} and what it painted", index + 1)
                            }
                        }
                    }
                    Err(_) => "The last slot stays".to_string(),
                };
                cx.say(message);
            }
            PanelEvent::Menu { id, index } if id == "mode" => {
                self.erase = *index == 1;
                cx.say(if self.erase {
                    "Drag to erase: the terrain gets transparent, lower levels show through in VTTs"
                } else {
                    "Drag to paint the chosen slot"
                });
            }
            PanelEvent::Button { id } if id == "remove" => {
                let message = match surface {
                    None => "Nothing painted here yet",
                    Some(Surface::Ground) => {
                        let level = cx.editor.scene().level.id;
                        match levels::remove_terrain(cx.editor, level) {
                            Ok(true) => "Removed this level's terrain – it is transparent now",
                            Ok(false) => "This level has no terrain",
                            Err(_) => "Could not remove the terrain",
                        }
                    }
                    Some(Surface::Paint(sheet)) => match terrain::remove_paint(cx.editor, sheet) {
                        Ok(true) => {
                            self.target = None;
                            "Removed the paint sheet"
                        }
                        Ok(false) => "There is no such sheet",
                        Err(_) => "Could not remove the sheet",
                    },
                };
                cx.say(message);
            }
            PanelEvent::Drop {
                id,
                index: Some(slot),
                asset,
            } if id == "slots" && *slot <= slot_count(cx.scene(), surface) => {
                self.assign(cx, *slot, asset.clone());
            }
            PanelEvent::Button { id } if id == "use" => match cx.picked_asset.cloned() {
                Some(asset) => self.assign(cx, self.slot, asset),
                None => cx.say("Pick a terrain texture in the library first"),
            },
            PanelEvent::Slider { id, value } if id == "strength" => {
                self.strength = value.clamp(STRENGTH.0, STRENGTH.1);
            }
            PanelEvent::Slider { id, value } if id == "hardness" => {
                self.hardness = value.clamp(0.0, 1.0);
            }
            PanelEvent::Slider { id, value } => {
                self.size.slid(id, *value);
            }
            _ => {}
        }
    }

    fn settings(&self) -> ToolSettings {
        let mut s = ToolSettings::new();
        self.size.save(&mut s);
        // "cover": strength per stroke (older "strength" values were per
        // dab, which adds up within a stroke, so they aren't taken over).
        s.insert("cover".into(), self.strength.to_string());
        s.insert("hardness".into(), self.hardness.to_string());
        s
    }

    fn restore(&mut self, settings: &ToolSettings) {
        self.size.restore(settings);
        let get = |key: &str| {
            settings
                .get(key)
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|v| v.is_finite())
        };
        if let Some(v) = get("cover") {
            self.strength = v.clamp(STRENGTH.0, STRENGTH.1);
        }
        if let Some(v) = get("hardness") {
            self.hardness = v.clamp(0.0, 1.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use mapsloth_application::{document::place_object, terrain::weights_at};
    use mapsloth_domain::geometry::Transform;

    use super::*;
    use crate::testing::Harness;

    fn texture(c: char) -> ContentHash {
        ContentHash::parse(&format!("sha256-{}", c.to_string().repeat(64))).unwrap()
    }

    #[test]
    fn the_eraser_makes_terrain_transparent_and_remove_drops_it() {
        let mut h = Harness::new();
        let mut tool = TerrainTool::default();
        h.drag_from(&mut tool, (2.0, 2.0), (3.0, 2.0));
        h.panel_event(
            &mut tool,
            PanelEvent::Menu {
                id: "mode".into(),
                index: 1,
            },
        );
        h.panel_event(
            &mut tool,
            PanelEvent::Slider {
                id: "strength".into(),
                value: 1.0,
            },
        );
        h.drag_from(&mut tool, (5.0, 5.0), (8.0, 5.0));
        let t = h.scene().terrain.as_ref().unwrap();
        let erased: f32 = weights_at(t, Point::new(6.5, 5.0)).iter().sum();
        assert!(erased < 0.05, "transparent: {erased}");
        let kept: f32 = weights_at(t, Point::new(1.0, 9.0)).iter().sum();
        assert!(kept > 0.99, "untouched stays covered: {kept}");

        h.panel_event(
            &mut tool,
            PanelEvent::Button {
                id: "remove".into(),
            },
        );
        assert!(h.scene().terrain.is_none());
        assert!(h.editor.undo().unwrap());
        assert!(h.scene().terrain.is_some(), "one undo step");
    }

    #[test]
    fn a_dropped_texture_fills_the_slot_and_a_stroke_paints_it_in_one_step() {
        let mut h = Harness::new();
        let mut tool = TerrainTool::default();
        h.panel_event(
            &mut tool,
            PanelEvent::Drop {
                id: "slots".into(),
                // The base slot, then "New slot".
                index: Some(1),
                asset: texture('b'),
            },
        );
        let terrain = h.scene().terrain.as_ref().unwrap();
        assert_eq!(terrain.slots[1], Some(texture('b')));
        let steps = h.editor.undo_label().map(str::to_string);
        h.drag_from(&mut tool, (5.0, 5.0), (8.0, 5.0));
        let w = weights_at(h.scene().terrain.as_ref().unwrap(), Point::new(6.5, 5.0));
        assert!(w[1] > 0.3, "slot 2 painted: {w:?}");
        assert!(h.editor.undo().unwrap());
        assert_eq!(
            h.editor.undo_label().map(str::to_string),
            steps,
            "one undo step"
        );
    }

    #[test]
    fn a_palette_colour_paints_the_chosen_slot_plainly() {
        let mut h = Harness::new();
        let mut tool = TerrainTool::default();
        // "New slot" after the base, then a colour.
        h.panel_event(
            &mut tool,
            PanelEvent::ListPick {
                id: "slots".into(),
                index: 1,
            },
        );
        let sand = Color::rgb(220, 200, 140);
        assert_eq!(tool.color_picked(&mut h.cx(), Some(sand)), Handled::Yes);
        let t = h.scene().terrain.as_ref().unwrap();
        assert_eq!((t.slot_count(), t.colors[1]), (2, Some(sand)));
        h.drag_from(&mut tool, (5.0, 5.0), (8.0, 5.0));
        let w = weights_at(h.scene().terrain.as_ref().unwrap(), Point::new(6.5, 5.0));
        assert!(w[1] > 0.3, "the colour slot paints: {w:?}");
    }

    #[test]
    fn slots_grow_past_four_and_shrink() {
        let mut h = Harness::new();
        let mut tool = TerrainTool::default();
        for i in 0..6 {
            h.panel_event(
                &mut tool,
                PanelEvent::Drop {
                    id: "slots".into(),
                    index: Some(i),
                    asset: texture('b'),
                },
            );
        }
        assert_eq!(h.scene().terrain.as_ref().unwrap().slot_count(), 6);
        let panel = h.panel(&tool);
        let entries = panel
            .widgets
            .iter()
            .find_map(|w| match w {
                Widget::Assets { items, .. } => Some(items.clone()),
                _ => None,
            })
            .unwrap();
        assert_eq!(entries.len(), 7, "six slots and New slot");
        assert!(
            entries[6].adds && entries[..6].iter().all(|e| !e.adds),
            "New slot is the \"+\" entry"
        );
        h.panel_event(
            &mut tool,
            PanelEvent::Remove {
                id: "slots".into(),
                index: 2,
            },
        );
        assert_eq!(h.scene().terrain.as_ref().unwrap().slot_count(), 5);
    }

    #[test]
    fn the_picked_asset_goes_into_the_chosen_slot() {
        let mut h = Harness::new();
        let mut tool = TerrainTool::default();
        h.panel_event(
            &mut tool,
            PanelEvent::ListPick {
                id: "slots".into(),
                index: 1,
            },
        );
        h.picked_asset = Some(texture('c'));
        h.panel_event(&mut tool, PanelEvent::Button { id: "use".into() });
        assert_eq!(
            h.scene().terrain.as_ref().unwrap().slots[1],
            Some(texture('c'))
        );
    }

    #[test]
    fn strength_hardness_and_size_are_kept_between_sessions() {
        let tool = TerrainTool {
            strength: 0.6,
            hardness: 0.8,
            size: BrushSize {
                radius: 5.0,
                cursor: None,
            },
            ..TerrainTool::default()
        };
        let mut restored = TerrainTool::default();
        restored.restore(&tool.settings());
        assert_eq!(
            (restored.strength, restored.hardness, restored.size.radius),
            (0.6, 0.8, 5.0)
        );
        // Older per-dab strengths aren't per-stroke ones: the default stays.
        let mut old = TerrainTool::default();
        old.restore(&[("strength-value".to_string(), "0.35".to_string())].into());
        assert_eq!(old.strength, 1.0);
    }

    #[test]
    fn a_picked_asset_goes_into_the_chosen_slot_and_keeps_the_tool() {
        let mut h = Harness::new();
        let mut tool = TerrainTool::default();
        h.panel_event(
            &mut tool,
            PanelEvent::ListPick {
                id: "slots".into(),
                index: 1,
            },
        );
        assert_eq!(tool.asset_picked(&mut h.cx(), &texture('a')), Handled::Yes);
        let t = h.scene().terrain.as_ref().unwrap();
        assert_eq!((t.slot_count(), &t.slots[1]), (2, &Some(texture('a'))));
    }

    #[test]
    fn shift_erases_while_painting_like_every_brush() {
        let mut h = Harness::new();
        let mut tool = TerrainTool::default();
        h.panel_event(
            &mut tool,
            PanelEvent::Slider {
                id: "strength".into(),
                value: 1.0,
            },
        );
        h.drag_from(&mut tool, (2.0, 2.0), (3.0, 2.0));
        h.modifiers.shift = true;
        h.drag_from(&mut tool, (5.0, 5.0), (8.0, 5.0));
        let t = h.scene().terrain.as_ref().unwrap();
        let erased: f32 = weights_at(t, Point::new(6.5, 5.0)).iter().sum();
        assert!(erased < 0.05, "transparent: {erased}");
    }

    #[test]
    fn paint_under_a_layers_objects_starts_transparent_and_leaves_the_ground_alone() {
        let mut h = Harness::new();
        let mut tool = TerrainTool::default();
        // The menu: ground, then per layer top first ("Objects", "Floor").
        h.panel_event(
            &mut tool,
            PanelEvent::Menu {
                id: "surface".into(),
                index: 1,
            },
        );
        let red = Color::rgb(200, 0, 0);
        assert_eq!(tool.color_picked(&mut h.cx(), Some(red)), Handled::Yes);
        h.panel_event(
            &mut tool,
            PanelEvent::Slider {
                id: "strength".into(),
                value: 1.0,
            },
        );
        h.drag_from(&mut tool, (5.0, 5.0), (8.0, 5.0));
        assert!(h.scene().terrain.is_none(), "the ground is untouched");
        let sheet = h
            .scene()
            .paints_on(LayerId(1))
            .next()
            .expect("a sheet on Objects");
        assert_eq!(sheet.above, None, "under all its objects");
        let painted: f32 = weights_at(&sheet.terrain, Point::new(6.5, 5.0))
            .iter()
            .sum();
        let clear: f32 = weights_at(&sheet.terrain, Point::new(1.0, 15.0))
            .iter()
            .sum();
        assert!(painted > 0.9 && clear < 0.01, "{painted} {clear}");
        h.panel_event(
            &mut tool,
            PanelEvent::Button {
                id: "remove".into(),
            },
        );
        assert!(h.scene().paints.is_empty());
    }

    #[test]
    fn a_new_sheet_goes_above_the_selected_object_and_moves_past_objects() {
        let mut h = Harness::new();
        let mut tool = TerrainTool::default();
        let place = |h: &mut Harness, x: f64| {
            place_object(
                &mut h.editor,
                &mut h.ids,
                LayerId(1),
                texture('a'),
                Transform::at(Point::new(x, 2.0)),
                Default::default(),
            )
            .unwrap()
        };
        let (a, b) = (place(&mut h, 2.0), place(&mut h, 3.0));
        h.selection.set([a]);
        h.panel_event(
            &mut tool,
            PanelEvent::Button {
                id: "new-sheet".into(),
            },
        );
        let sheet = h.scene().paints.first().expect("a sheet").id;
        assert_eq!(h.scene().paint(sheet).unwrap().above, Some(a));
        // It is the one painted now, and listed in the menu.
        let menu = h.panel(&tool).widgets.into_iter().find_map(|w| match w {
            Widget::Menu {
                id,
                options,
                selected,
            } if id == "surface" => Some((options, selected)),
            _ => None,
        });
        let (options, selected) = menu.unwrap();
        assert!(options[selected].contains("above"), "{options:?}");
        h.panel_event(
            &mut tool,
            PanelEvent::Button {
                id: "sheet-up".into(),
            },
        );
        assert_eq!(h.scene().paint(sheet).unwrap().above, Some(b));
        assert!(
            tool.overlay(&h.view()).len() == 2,
            "the brush and b's outline"
        );
    }
}
