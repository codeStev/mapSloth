//! The Scatter tool: drag to scatter copies of a mix of assets with random
//! rotation, size and mirroring onto the target layer. A drag is one undo step.

use mapsloth_application::scatter::{self, Rng, Scatter};
use mapsloth_domain::{
    color::{Appearance, Color},
    geometry::Point,
    scene::ContentHash,
};
use mapsloth_plugin_api::{
    AssetItem, Cursor, Drops, Handled, Panel, PanelEvent, PointerEvent, PointerPhase, Shape, Tool,
    ToolContext, ToolKey, ToolSettings, ToolView, Widget,
};

use crate::brush::{self, BrushSize};

/// Densities in menu order, objects per square cell.
const DENSITIES: [(f64, &str); 3] = [(0.1, "Sparse"), (0.3, "Medium"), (0.6, "Dense")];

/// Scatters assets.
#[derive(Debug)]
pub struct ScatterTool {
    size: BrushSize,
    /// The assets to mix, each with the colour its copies get (empty: the
    /// picked asset in the palette colour).
    mix: Vec<(ContentHash, Option<Color>)>,
    /// The entry a palette colour goes to.
    selected: Option<usize>,
    /// Index into [`DENSITIES`].
    density: usize,
    /// Seeded from the id generator on first use.
    rng: Option<Rng>,
    /// Where the last dab of the stroke in progress was.
    last: Option<Point>,
}

impl Default for ScatterTool {
    fn default() -> Self {
        Self {
            size: BrushSize::default(),
            mix: Vec::new(),
            selected: None,
            density: 1,
            rng: None,
            last: None,
        }
    }
}

impl ScatterTool {
    fn dab(&mut self, cx: &mut ToolContext, at: Point) {
        let entries: Vec<(ContentHash, Option<Color>)> = if self.mix.is_empty() {
            cx.picked_asset
                .map(|h| (h.clone(), cx.color))
                .into_iter()
                .collect()
        } else {
            self.mix.clone()
        };
        if entries.is_empty() {
            cx.say(
                "Add assets to the Scatter list (drop them on it) or pick one in the Assets panel",
            );
            return;
        }
        let Some(layer) = cx.target_layer else {
            cx.say("The map has no layer for objects");
            return;
        };
        let view = cx.view();
        let mix: Vec<(ContentHash, Appearance)> = entries
            .into_iter()
            .map(|(h, color)| {
                let appearance = view.appearance_in(&h, color);
                (h, appearance)
            })
            .collect();
        let brush = Scatter {
            center: at,
            radius: self.size.radius,
            density: DENSITIES[self.density].0,
            scale_jitter: 0.15,
        };
        let rng = self
            .rng
            .get_or_insert_with(|| Rng::new(cx.ids.next_id() as u64));
        let result = scatter::scatter(cx.editor, layer, cx.ids, cx.assets, &mix, brush, rng);
        cx.say(match result {
            Ok(_) => "Scattering – drag to cover more ground".to_string(),
            Err(e) => format!("Could not scatter: {e}"),
        });
    }

    /// Adds `asset` in the current palette colour (the same asset may come
    /// in several colours).
    fn add(&mut self, cx: &mut ToolContext, asset: ContentHash) {
        let entry = (asset, cx.color);
        if self.mix.contains(&entry) {
            cx.say("That asset is already in the Scatter list in this colour");
        } else {
            self.mix.push(entry);
            self.selected = Some(self.mix.len() - 1);
            cx.say("Added to the Scatter list – pick a colour to change it, drag on the map to scatter");
        }
    }
}

impl Tool for ScatterTool {
    fn id(&self) -> &str {
        "mapsloth.scatter"
    }

    fn name(&self) -> &str {
        "Scatter"
    }

    fn shortcut(&self) -> Option<char> {
        Some('0')
    }

    fn hint(&self) -> &str {
        "Drag to scatter the picked asset with random rotation, size and mirroring. [ and ] change the brush size."
    }

    fn cursor(&self) -> Cursor {
        Cursor::Crosshair
    }

    fn is_brush(&self) -> bool {
        true
    }

    fn deactivate(&mut self, cx: &mut ToolContext) {
        if self.last.take().is_some() {
            cx.editor.commit_transaction();
        }
        self.size.cursor = None;
    }

    fn key(&mut self, cx: &mut ToolContext, key: ToolKey) -> Handled {
        if key == ToolKey::Escape && self.last.take().is_some() {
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
                cx.editor.begin_transaction("scatter");
                self.dab(cx, event.world);
                self.last = Some(event.world);
            }
            PointerPhase::Drag => {
                // A new dab every half cell of movement.
                if let Some(last) = self.last
                    && (event.world.x - last.x).hypot(event.world.y - last.y) >= 0.5
                {
                    self.last = Some(event.world);
                    self.dab(cx, event.world);
                }
            }
            PointerPhase::Release => {
                if self.last.take().is_some() {
                    cx.editor.commit_transaction();
                }
            }
            PointerPhase::Hover => {}
        }
    }

    fn overlay(&self, view: &ToolView) -> Vec<Shape> {
        vec![self.size.outline(view)]
    }

    // The picked asset is what goes into the panel: stay in this tool.
    fn asset_picked(&mut self, cx: &mut ToolContext, _asset: &ContentHash) -> Handled {
        cx.say("Picked – drop it on the Scatter list or use “Add picked asset”");
        Handled::Yes
    }

    fn color_picked(&mut self, cx: &mut ToolContext, color: Option<Color>) -> Handled {
        let Some(entry) = self.selected.and_then(|i| self.mix.get_mut(i)) else {
            return Handled::No;
        };
        entry.1 = color;
        cx.say("Copies of this asset get the new colour");
        Handled::Yes
    }

    fn panel(&self, view: &ToolView) -> Panel {
        let items = self
            .mix
            .iter()
            .enumerate()
            .map(|(i, (h, color))| AssetItem {
                asset: Some(h.clone()),
                selected: self.selected == Some(i),
                color: *color,
                ..AssetItem::default()
            })
            .collect();
        Panel {
            widgets: vec![
                Widget::Caption("Assets (a random one per copy)".into()),
                Widget::Assets {
                    id: "mix".into(),
                    items,
                    empty: "Drop assets here – until then the picked asset is scattered.".into(),
                    removable: true,
                    drops: Drops::Widget,
                },
                Widget::Hint(
                    "Each asset keeps its colour: click one, then a palette colour to change it."
                        .into(),
                ),
                Widget::Button {
                    id: "add".into(),
                    label: "Add picked asset".into(),
                    enabled: view.picked_asset.is_some(),
                },
                Widget::Caption("Density".into()),
                Widget::Menu {
                    id: "density".into(),
                    options: DENSITIES.iter().map(|d| d.1.to_string()).collect(),
                    selected: self.density,
                },
                self.size.slider(),
            ],
        }
    }

    fn panel_event(&mut self, cx: &mut ToolContext, event: &PanelEvent) {
        match event {
            PanelEvent::Drop { id, asset, .. } if id == "mix" => self.add(cx, asset.clone()),
            PanelEvent::Remove { id, index } if id == "mix" && *index < self.mix.len() => {
                self.mix.remove(*index);
                self.selected = None;
            }
            PanelEvent::ListPick { id, index } if id == "mix" && *index < self.mix.len() => {
                // Clicking the selected entry again deselects it.
                self.selected = (self.selected != Some(*index)).then_some(*index);
            }
            PanelEvent::Button { id } if id == "add" => match cx.picked_asset.cloned() {
                Some(asset) => self.add(cx, asset),
                None => cx.say("Pick an asset in the Assets panel first"),
            },
            PanelEvent::Menu { id, index } if id == "density" && *index < DENSITIES.len() => {
                self.density = *index;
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
        s.insert("density".into(), self.density.to_string());
        s
    }

    fn restore(&mut self, settings: &ToolSettings) {
        self.size.restore(settings);
        if let Some(i) = brush::option(&DENSITIES, settings, "density") {
            self.density = i;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Harness;

    fn asset(c: char) -> ContentHash {
        ContentHash::parse(&format!("sha256-{}", c.to_string().repeat(64))).unwrap()
    }

    #[test]
    fn a_drag_scatters_the_mix_in_one_undo_step() {
        let mut h = Harness::new();
        let mut tool = ScatterTool::default();
        for c in ['a', 'b'] {
            h.panel_event(
                &mut tool,
                PanelEvent::Drop {
                    id: "mix".into(),
                    index: None,
                    asset: asset(c),
                },
            );
        }
        h.drag_from(&mut tool, (5.0, 5.0), (12.0, 5.0));
        let objects = &h.scene().objects;
        assert!(objects.len() > 3, "{} copies", objects.len());
        assert!(
            objects
                .iter()
                .all(|o| o.asset == asset('a') || o.asset == asset('b'))
        );
        assert!(h.editor.undo().unwrap());
        assert!(h.scene().objects.is_empty());
    }

    #[test]
    fn without_a_mix_the_picked_asset_is_scattered() {
        let mut h = Harness::new();
        let mut tool = ScatterTool::default();
        h.click(&mut tool, 5.0, 5.0);
        assert!(h.scene().objects.is_empty());
        assert!(h.status.starts_with("Add assets"), "{}", h.status);
        h.picked_asset = Some(asset('c'));
        h.click(&mut tool, 5.0, 5.0);
        assert!(!h.scene().objects.is_empty());
    }

    #[test]
    fn each_entry_scatters_in_its_own_colour() {
        let mut h = Harness::new();
        let mut tool = ScatterTool::default();
        let (red, blue) = (Color::rgb(200, 0, 0), Color::rgb(0, 0, 200));
        let drop = |c: char| PanelEvent::Drop {
            id: "mix".into(),
            index: None,
            asset: asset(c),
        };
        h.color = Some(red);
        h.panel_event(&mut tool, drop('a'));
        h.color = None;
        h.panel_event(&mut tool, drop('b'));
        // The new entry is selected: a palette pick recolours it only.
        assert_eq!(tool.color_picked(&mut h.cx(), Some(blue)), Handled::Yes);
        assert_eq!(
            tool.mix,
            vec![(asset('a'), Some(red)), (asset('b'), Some(blue))]
        );
        h.panel_event(
            &mut tool,
            PanelEvent::ListPick {
                id: "mix".into(),
                index: 1,
            },
        );
        assert_eq!(
            tool.color_picked(&mut h.cx(), Some(red)),
            Handled::No,
            "deselected"
        );
    }

    #[test]
    fn the_mix_takes_each_asset_once_and_removes_entries() {
        let mut h = Harness::new();
        let mut tool = ScatterTool::default();
        h.picked_asset = Some(asset('a'));
        h.panel_event(&mut tool, PanelEvent::Button { id: "add".into() });
        h.panel_event(&mut tool, PanelEvent::Button { id: "add".into() });
        assert_eq!(tool.mix.len(), 1, "same asset, same colour");
        h.panel_event(
            &mut tool,
            PanelEvent::Remove {
                id: "mix".into(),
                index: 0,
            },
        );
        assert!(tool.mix.is_empty());
    }

    #[test]
    fn picking_an_asset_keeps_the_tool() {
        let mut h = Harness::new();
        let mut tool = ScatterTool::default();
        assert_eq!(tool.asset_picked(&mut h.cx(), &asset('a')), Handled::Yes);
    }
}
