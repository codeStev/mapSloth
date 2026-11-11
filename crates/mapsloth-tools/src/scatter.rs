//! The Scatter tool: drag to scatter copies of a mix of assets with random
//! rotation, size and mirroring onto the target layer. A drag is one undo step.

use mapsloth_application::scatter::{self, Rng, Scatter};
use mapsloth_domain::{color::Appearance, geometry::Point, scene::ContentHash};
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
    /// The assets to mix (empty: the picked asset).
    mix: Vec<ContentHash>,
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
            density: 1,
            rng: None,
            last: None,
        }
    }
}

impl ScatterTool {
    fn dab(&mut self, cx: &mut ToolContext, at: Point) {
        let hashes: Vec<ContentHash> = if self.mix.is_empty() {
            cx.picked_asset.into_iter().cloned().collect()
        } else {
            self.mix.clone()
        };
        if hashes.is_empty() {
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
        let mix: Vec<(ContentHash, Appearance)> = hashes
            .into_iter()
            .map(|h| {
                let appearance = view.appearance(&h);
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

    fn add(&mut self, cx: &mut ToolContext, asset: ContentHash) {
        if self.mix.contains(&asset) {
            cx.say("That asset is already in the Scatter list");
        } else {
            self.mix.push(asset);
            cx.say("Added to the Scatter list – drag on the map");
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

    fn panel(&self, view: &ToolView) -> Panel {
        let items = self
            .mix
            .iter()
            .map(|h| AssetItem {
                asset: Some(h.clone()),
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
    fn the_mix_takes_each_asset_once_and_removes_entries() {
        let mut h = Harness::new();
        let mut tool = ScatterTool::default();
        h.picked_asset = Some(asset('a'));
        h.panel_event(&mut tool, PanelEvent::Button { id: "add".into() });
        h.panel_event(&mut tool, PanelEvent::Button { id: "add".into() });
        assert_eq!(tool.mix.len(), 1);
        h.panel_event(
            &mut tool,
            PanelEvent::Remove {
                id: "mix".into(),
                index: 0,
            },
        );
        assert!(tool.mix.is_empty());
    }
}
