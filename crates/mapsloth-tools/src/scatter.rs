//! The Scatter tool: drag to scatter copies of a mix of assets with random
//! rotation, size and mirroring onto the target layer; Shift-drag removes
//! copies of them, like Shift erases in every brush. A drag is one undo step.

use mapsloth_application::{
    scatter::{self, Rng, Scatter},
    selection::SelectionColor,
};
use mapsloth_domain::{
    color::{Appearance, Color},
    geometry::Point,
    scene::ContentHash,
};
use mapsloth_plugin_api::{
    AssetItem, Cursor, Drops, Handled, Panel, PanelEvent, PointerEvent, PointerPhase, Shape, Tool,
    ToolContext, ToolKey, ToolSettings, ToolView, Widget,
};

use crate::{
    brush::{self, BrushSize},
    cancel,
};

/// Densities in menu order, objects per square cell.
/// A drag scatters anew after so many cells.
const DAB_EVERY: f64 = 0.5;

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
    /// Where the last dab of the stroke in progress was, and whether it removes.
    last: Option<(Point, bool)>,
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
    /// The assets scattered: the mix, or while it is empty the picked asset.
    fn entries(&self, cx: &ToolContext) -> Vec<(ContentHash, Option<Color>)> {
        if self.mix.is_empty() {
            cx.picked_asset
                .map(|h| (h.clone(), cx.color))
                .into_iter()
                .collect()
        } else {
            self.mix.clone()
        }
    }

    /// Removes copies of the scattered assets under the brush.
    fn remove(&self, cx: &mut ToolContext, at: Point) {
        let assets: Vec<ContentHash> = self.entries(cx).into_iter().map(|(h, _)| h).collect();
        let Some(layer) = cx.target_layer else {
            return;
        };
        let result = scatter::unscatter(cx.editor, layer, &assets, at, self.size.radius);
        if let Err(e) = result {
            cx.say(format!("Could not remove: {e}"));
        }
    }

    fn dab(&mut self, cx: &mut ToolContext, at: Point) {
        let entries = self.entries(cx);
        if entries.is_empty() {
            cx.say(cx.view().says(
                "Add assets to the Scatter list (drop them on it) or pick one in the library",
                "Tap assets in the Library to add them to the Scatter list",
            ));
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
        Some('4')
    }

    fn group(&self) -> &str {
        "objects"
    }

    fn asset_category(&self) -> &str {
        "objects"
    }

    fn icon(&self) -> &str {
        "M8 5.5a1.5 1.5 0 1 1-3 0a1.5 1.5 0 1 1 3 0zM19 7a1.5 1.5 0 1 1-3 0a1.5 1.5 0 1 1 3 0zM13 12.5a1.5 1.5 0 1 1-3 0a1.5 1.5 0 1 1 3 0zM7.5 18a1.5 1.5 0 1 1-3 0a1.5 1.5 0 1 1 3 0zM19.5 17.5a1.5 1.5 0 1 1-3 0a1.5 1.5 0 1 1 3 0z"
    }

    fn hint(&self) -> &str {
        "Drag to scatter the assets in the list (or the picked one) with random rotation, size and mirroring; Shift-drag removes copies of them. Click an asset to add it to the list. [ and ] change the brush size."
    }
    fn touch_switch(&self) -> Option<&str> {
        Some("Remove copies")
    }

    fn touch_hint(&self) -> &str {
        "Drag to scatter the assets in the list (or the picked one) with random rotation, size and mirroring; with Remove copies on (or the pen's button held) it removes copies of them. Tap an asset in the Library to add it to the list. The Size slider changes the brush."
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
            return cancel(cx);
        }
        self.size.key(key)
    }

    fn pointer(&mut self, cx: &mut ToolContext, event: &PointerEvent) {
        self.size.cursor = Some(event.world);
        match event.phase {
            PointerPhase::Press => {
                // Shift removes instead, for this drag; so does a pen's
                // eraser end (ADR-0103).
                let remove = event.modifiers.shift || event.is_eraser();
                cx.editor.begin_transaction(if remove {
                    "remove scattered objects"
                } else {
                    "scatter"
                });
                if remove {
                    self.remove(cx, event.world);
                } else {
                    self.dab(cx, event.world);
                }
                self.last = Some((event.world, remove));
            }
            PointerPhase::Drag => {
                // A new dab every half cell of movement, also where a fast
                // drag reports few points.
                let Some((last, remove)) = self.last else {
                    return;
                };
                let (dx, dy) = (event.world.x - last.x, event.world.y - last.y);
                let steps = (event.world.distance(last) / DAB_EVERY).floor();
                for step in 1..=steps as usize {
                    let share = step as f64 * DAB_EVERY / event.world.distance(last);
                    let at = Point::new(last.x + dx * share, last.y + dy * share);
                    self.last = Some((at, remove));
                    if remove {
                        self.remove(cx, at);
                    } else {
                        self.dab(cx, at);
                    }
                }
            }
            PointerPhase::Release => {
                if let Some((_, remove)) = self.last.take() {
                    cx.editor.commit_transaction();
                    if remove {
                        cx.say("Removed scattered copies");
                    }
                }
            }
            PointerPhase::Hover => {}
        }
    }

    fn overlay(&self, view: &ToolView) -> Vec<Shape> {
        vec![self.size.outline(view)]
    }

    // Like the Fill, Wall and Path tools: a clicked asset goes into the
    // panel, here onto the list.
    fn asset_picked(&mut self, cx: &mut ToolContext, asset: &ContentHash) -> Handled {
        self.add(cx, asset.clone());
        Handled::Yes
    }

    fn color_target(&self, _view: &ToolView) -> Option<String> {
        Some(match self.selected {
            Some(i) => format!("A colour recolours list entry {}", i + 1),
            None => "A colour is for assets added next".into(),
        })
    }

    fn color_shown(&self, _view: &ToolView) -> Option<SelectionColor> {
        let (_, color) = self.selected.and_then(|i| self.mix.get(i))?;
        Some(SelectionColor::One(*color))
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
        let mut items: Vec<AssetItem> = self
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
        // The "+" entry: drop an asset on it (or anywhere on the list), or
        // click it to add the picked one.
        items.push(AssetItem {
            caption: "Add".into(),
            empty: match (view.touch, self.mix.is_empty()) {
                (true, _) => "Add the picked asset".into(),
                (false, true) => "Drop assets here".into(),
                (false, false) => "Drop another asset here".into(),
            },
            adds: true,
            ..AssetItem::default()
        });
        Panel::new(vec![
            Widget::Caption("Assets (a random one per copy)".into()),
            Widget::Assets {
                id: "mix".into(),
                items,
                empty: String::new(),
                removable: true,
                drops: Drops::Widget,
            },
            Widget::Hint(
                view.says(
                    "Each asset keeps its colour: click one, then a palette colour to change it.",
                    "Each asset keeps its colour: tap one, then a palette colour to change it.",
                )
                .into(),
            ),
            Widget::Caption("Density".into()),
            Widget::Menu {
                id: "density".into(),
                options: DENSITIES.iter().map(|d| d.1.to_string()).collect(),
                selected: self.density,
            },
            self.size.slider(view),
            Widget::Hint(
                view.says(
                    "Shift-drag removes copies of the listed assets.",
                    "Holding the pen's button removes copies of the listed assets.",
                )
                .into(),
            ),
        ])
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
            PanelEvent::ListPick { id, index } if id == "mix" && *index == self.mix.len() => {
                match cx.picked_asset.cloned() {
                    Some(asset) => self.add(cx, asset),
                    None => cx.say("Pick an asset in the library first"),
                }
            }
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
    use mapsloth_plugin_api::PointerKind;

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
    fn a_fast_drag_leaves_no_gaps() {
        let mut h = Harness::new();
        let mut tool = ScatterTool::default();
        h.picked_asset = Some(asset('c'));
        h.drag_from(&mut tool, (5.0, 5.0), (35.0, 5.0));
        let mut xs: Vec<f64> = h
            .scene()
            .objects
            .iter()
            .map(|o| o.transform.position.x)
            .collect();
        xs.sort_by(f64::total_cmp);
        let gap = xs.windows(2).map(|w| w[1] - w[0]).fold(0.0, f64::max);
        assert!(gap < 4.0, "a gap of {gap} cells");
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
        // The "+" entry after the list adds the picked asset.
        let plus = |n: usize| PanelEvent::ListPick {
            id: "mix".into(),
            index: n,
        };
        h.panel_event(&mut tool, plus(0));
        h.panel_event(&mut tool, plus(1));
        assert_eq!(tool.mix.len(), 1, "same asset, same colour");
        let panel = h.panel(&tool);
        let entries = panel
            .widgets
            .iter()
            .find_map(|w| match w {
                Widget::Assets { items, .. } => Some(items.clone()),
                _ => None,
            })
            .unwrap();
        assert_eq!(entries.len(), 2, "the asset and the \"+\" entry");
        assert!(entries[1].adds && !entries[0].adds);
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
    fn a_picked_asset_joins_the_list_and_keeps_the_tool() {
        let mut h = Harness::new();
        let mut tool = ScatterTool::default();
        assert_eq!(tool.asset_picked(&mut h.cx(), &asset('a')), Handled::Yes);
        assert_eq!(tool.mix, vec![(asset('a'), None)]);
    }

    #[test]
    fn shift_drag_removes_copies_of_the_listed_assets_in_one_step() {
        let mut h = Harness::new();
        let mut tool = ScatterTool::default();
        tool.asset_picked(&mut h.cx(), &asset('a'));
        h.drag_from(&mut tool, (5.0, 5.0), (12.0, 5.0));
        let scattered = h.scene().objects.len();
        assert!(scattered > 3);
        h.modifiers.shift = true;
        h.drag_from(&mut tool, (5.0, 5.0), (12.0, 5.0));
        assert!(h.scene().objects.len() < scattered / 2, "most are gone");
        assert!(h.editor.undo().unwrap());
        assert_eq!(h.scene().objects.len(), scattered, "one undo step");
    }

    #[test]
    fn a_pen_s_eraser_end_removes_like_shift() {
        let mut h = Harness::new();
        let mut tool = ScatterTool::default();
        tool.asset_picked(&mut h.cx(), &asset('a'));
        h.drag_from(&mut tool, (5.0, 5.0), (12.0, 5.0));
        let scattered = h.scene().objects.len();
        h.kind = PointerKind::Eraser;
        h.drag_from(&mut tool, (5.0, 5.0), (12.0, 5.0));
        assert!(h.scene().objects.len() < scattered / 2, "most are gone");
    }
}
