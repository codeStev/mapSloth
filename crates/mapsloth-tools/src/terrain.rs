//! The Terrain tool: paint the terrain's texture slots with a soft brush
//! (ADR-0028), or paint on a layer (ADR-0056): the same slots of textures
//! or plain colours, above the layer's floors and below its objects,
//! transparent where nothing is painted. The eraser makes it transparent
//! (levels below show through); Shift does the other mode for one drag,
//! like in every brush. A level's terrain or a layer's paint can be
//! removed as a whole. A drag is one undo step.

use mapsloth_application::{
    levels,
    terrain::{self, Brush},
};
use mapsloth_domain::{
    color::Color,
    geometry::Point,
    id::{LayerId, SceneId},
    scene::{ContentHash, Scene},
    terrain::{MAX_SLOTS, Surface},
};
use mapsloth_plugin_api::{
    AssetItem, Cursor, Drops, Handled, Panel, PanelEvent, PointerEvent, PointerPhase, Shape, Tool,
    ToolContext, ToolKey, ToolSettings, ToolView, Widget,
};

use crate::brush::{self, BrushSize};

/// Range of the brush strength: how far one dab moves the weights.
const STRENGTH: (f64, f64) = (0.05, 1.0);
/// Strengths of the former Soft/Medium/Strong menu (older settings).
const OLD_STRENGTHS: [f64; 3] = [0.15, 0.35, 0.8];

/// Paints terrain.
#[derive(Debug)]
pub struct TerrainTool {
    size: BrushSize,
    /// The slot painted.
    slot: usize,
    /// How far one dab moves the weights, within [`STRENGTH`].
    strength: f64,
    /// Erases to transparency instead of painting a slot.
    erase: bool,
    /// The stroke in progress: last dab and whether it erases.
    stroke: Option<(Point, bool)>,
    /// The layer painted on and the map it was chosen in (`None`, another
    /// map or gone: the ground terrain).
    layer: Option<(SceneId, LayerId)>,
}

impl Default for TerrainTool {
    fn default() -> Self {
        Self {
            size: BrushSize::default(),
            slot: 0,
            strength: 0.35,
            erase: false,
            stroke: None,
            layer: None,
        }
    }
}

impl TerrainTool {
    /// What the tool paints on in `scene`.
    fn surface(&self, scene: &Scene) -> Surface {
        match self.layer {
            Some((map, layer)) if map == scene.id && scene.layer(layer).is_some() => {
                Surface::Layer(layer)
            }
            _ => Surface::Ground,
        }
    }

    fn dab(&self, cx: &mut ToolContext, at: Point, erase: bool) {
        let surface = self.surface(cx.scene());
        if !erase && self.slot >= slot_count(cx.scene(), surface) {
            cx.say("Drop a texture on New slot first, or pick a slot to paint with");
            return;
        }
        let brush = Brush {
            center: at,
            radius: self.size.radius,
            slot: self.slot,
            strength: self.strength,
            erase,
        };
        if let Err(e) = terrain::paint(cx.editor, surface, brush) {
            cx.say(format!("Could not paint: {e}"));
        }
    }

    fn assign(&mut self, cx: &mut ToolContext, slot: usize, asset: ContentHash) {
        let surface = self.surface(cx.scene());
        let message = match terrain::set_slot(cx.editor, surface, slot, Some(asset)) {
            Ok(()) => {
                self.slot = slot;
                format!(
                    "Slot {} uses the asset – drag on the map to paint it",
                    slot + 1
                )
            }
            Err(e) => format!("Could not set the terrain texture: {e}"),
        };
        cx.say(message);
    }
}

/// How many slots `surface` has (one before anything is painted).
fn slot_count(scene: &Scene, surface: Surface) -> usize {
    scene.surface(surface).map_or(1, |t| t.slot_count())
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

    fn hint(&self) -> &str {
        "Drag to paint the chosen slot, or erase in Erase mode (Shift: the other one), on the ground terrain or on the layer chosen under Paint on. Click an asset to put it into the chosen slot. [ and ] change the brush size."
    }

    fn cursor(&self) -> Cursor {
        Cursor::Crosshair
    }

    fn is_brush(&self) -> bool {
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
                self.dab(cx, event.world, erase);
                self.stroke = Some((event.world, erase));
            }
            PointerPhase::Drag => {
                if let Some((last, erase)) = self.stroke {
                    let spacing = (self.size.radius * 0.25).max(0.05);
                    for p in brush::along(last, event.world, spacing) {
                        self.dab(cx, p, erase);
                    }
                    self.stroke = Some((event.world, erase));
                }
            }
            PointerPhase::Release => {
                if let Some((_, erase)) = self.stroke.take() {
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
        vec![self.size.outline(view)]
    }

    // A palette colour paints the chosen slot (or a new one) plainly.
    fn color_picked(&mut self, cx: &mut ToolContext, color: Option<Color>) -> Handled {
        let Some(color) = color else {
            return Handled::Yes;
        };
        let surface = self.surface(cx.scene());
        let slot = self.slot.min(slot_count(cx.scene(), surface));
        let message = match terrain::set_slot_color(cx.editor, surface, slot, color) {
            Ok(()) => {
                self.slot = slot;
                self.erase = false;
                format!(
                    "Slot {} is plain {} – drag on the map to paint it",
                    slot + 1,
                    color.to_hex()
                )
            }
            Err(e) => format!("Could not set the colour: {e}"),
        };
        cx.say(message);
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
        let ground = surface == Surface::Ground;
        let (slots, colors): (Vec<Option<ContentHash>>, Vec<Option<Color>>) = view
            .scene
            .surface(surface)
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
                }
            })
            .collect();
        // One more entry that adds a slot.
        if count < MAX_SLOTS {
            items.push(AssetItem {
                asset: None,
                caption: "New slot".into(),
                empty: "Drop a texture or pick a colour to add a slot".into(),
                selected: self.slot >= count,
                color: None,
            });
        }
        // Paint on: the ground terrain, or a layer (top layer first, like
        // the Layers list).
        let layers = &view.scene.layers;
        let mut surfaces = vec!["Ground terrain (below all layers)".to_string()];
        surfaces.extend(layers.iter().rev().map(|l| format!("Layer “{}”", l.name)));
        let chosen = match surface {
            Surface::Ground => 0,
            Surface::Layer(id) => layers
                .iter()
                .rev()
                .position(|l| l.id == id)
                .map_or(0, |i| i + 1),
        };
        let (removed, remove_label) = if ground {
            (
                "× removes a slot (its paint goes to the base).",
                "Remove all terrain on this level",
            )
        } else {
            (
                "× removes a slot and what it painted.",
                "Remove all paint on this layer",
            )
        };
        Panel::new(vec![
                Widget::Caption("Paint on".into()),
                Widget::Menu {
                    id: "surface".into(),
                    options: surfaces,
                    selected: chosen,
                },
                Widget::Hint(
                    if ground {
                        "The ground lies below every layer. Choose a layer to paint over its floors (and over the layers below it), under its objects."
                    } else {
                        "Paint on a layer lies over its floors and the layers below, under its objects; where nothing is painted it is transparent."
                    }
                    .into(),
                ),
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
                    id: "strength".into(),
                    label: format!("Strength: {:.0} %", self.strength * 100.0),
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
                    enabled: view.scene.surface(surface).is_some(),
                },
        ])
    }

    fn panel_event(&mut self, cx: &mut ToolContext, event: &PanelEvent) {
        let surface = self.surface(cx.scene());
        match event {
            PanelEvent::Menu { id, index } if id == "surface" => {
                let layers = &cx.scene().layers;
                let layer = index
                    .checked_sub(1)
                    .and_then(|i| layers.len().checked_sub(i + 1))
                    .and_then(|i| layers.get(i))
                    .map(|l| (l.name.clone(), l.id));
                let map = cx.scene().id;
                self.layer = layer.as_ref().map(|(_, id)| (map, *id));
                self.slot = 0;
                cx.say(match layer {
                    Some((name, _)) => format!("Painting on layer “{name}”"),
                    None => "Painting the ground terrain".to_string(),
                });
            }
            PanelEvent::ListPick { id, index } if id == "slots" && *index < MAX_SLOTS => {
                self.slot = *index;
                self.erase = false;
            }
            PanelEvent::Remove { id, index } if id == "slots" => {
                let count = slot_count(cx.scene(), surface);
                if *index >= count {
                    return;
                }
                let message = match terrain::remove_slot(cx.editor, surface, *index) {
                    Ok(()) => {
                        if self.slot >= *index && self.slot > 0 {
                            self.slot -= 1;
                        }
                        match surface {
                            Surface::Ground => {
                                format!("Removed slot {} – its paint went to the base", index + 1)
                            }
                            Surface::Layer(_) => {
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
                    Surface::Ground => {
                        let level = cx.editor.scene().level.id;
                        match levels::remove_terrain(cx.editor, level) {
                            Ok(true) => "Removed this level's terrain – it is transparent now",
                            Ok(false) => "This level has no terrain",
                            Err(_) => "Could not remove the terrain",
                        }
                    }
                    Surface::Layer(layer) => match terrain::remove_paint(cx.editor, layer) {
                        Ok(true) => "Removed the paint on this layer",
                        Ok(false) => "This layer has no paint",
                        Err(_) => "Could not remove the paint",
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
                None => cx.say("Pick a terrain texture in the Assets panel first"),
            },
            PanelEvent::Slider { id, value } if id == "strength" => {
                self.strength = value.clamp(STRENGTH.0, STRENGTH.1);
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
        s.insert("strength-value".into(), self.strength.to_string());
        s
    }

    fn restore(&mut self, settings: &ToolSettings) {
        self.size.restore(settings);
        let value = settings
            .get("strength-value")
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .or_else(|| {
                brush::option(&OLD_STRENGTHS, settings, "strength").map(|i| OLD_STRENGTHS[i])
            });
        if let Some(v) = value {
            self.strength = v.clamp(STRENGTH.0, STRENGTH.1);
        }
    }
}

#[cfg(test)]
mod tests {
    use mapsloth_application::terrain::weights_at;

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
                Widget::Assets { items, .. } => Some(items.len()),
                _ => None,
            })
            .unwrap();
        assert_eq!(entries, 7, "six slots and New slot");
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
    fn strength_and_size_are_kept_between_sessions() {
        let tool = TerrainTool {
            strength: 0.6,
            size: BrushSize {
                radius: 5.0,
                cursor: None,
            },
            ..TerrainTool::default()
        };
        let mut restored = TerrainTool::default();
        restored.restore(&tool.settings());
        assert_eq!((restored.strength, restored.size.radius), (0.6, 5.0));
        // The former menu's index still works.
        let mut old = TerrainTool::default();
        old.restore(&[("strength".to_string(), "2".to_string())].into());
        assert_eq!(old.strength, 0.8);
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
    fn paint_on_a_layer_starts_transparent_and_leaves_the_ground_alone() {
        let mut h = Harness::new();
        let mut tool = TerrainTool::default();
        // The menu: ground, then the layers top first (Objects, Floor).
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
        let paint = h.scene().paint(LayerId(1)).expect("paint on Objects");
        let painted: f32 = weights_at(paint, Point::new(6.5, 5.0)).iter().sum();
        let clear: f32 = weights_at(paint, Point::new(1.0, 15.0)).iter().sum();
        assert!(painted > 0.9 && clear < 0.01, "{painted} {clear}");
        h.panel_event(
            &mut tool,
            PanelEvent::Button {
                id: "remove".into(),
            },
        );
        assert!(h.scene().paints.is_empty());
    }
}
