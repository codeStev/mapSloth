//! The Terrain tool: paint the terrain's texture slots with a soft brush
//! (ADR-0028), or paint sheets on a layer (ADR-0056): the same slots of
//! textures or plain colours, above the layer's floors and, in the layer's
//! object order, under all its objects or right above a chosen one;
//! transparent where nothing is painted. The eraser makes it transparent
//! (levels below show through); Shift does the other mode for one drag,
//! like in every brush. A level's terrain or a sheet can be removed as a
//! whole. A drag is one undo step.

use std::{cell::RefCell, sync::Arc};

use mapsloth_application::{
    ports::{AssetLookup, DecodedImage},
    selection::SelectionColor,
    terrain::{self, Brush},
};
use mapsloth_domain::{
    color::Color,
    geometry::{Point, Rect},
    id::{LayerId, PaintId, SceneId},
    scene::{ContentHash, Scene},
    terrain::{MAX_SLOTS, Surface},
};
use mapsloth_plugin_api::{
    AssetItem, Cursor, Drops, Handled, Panel, PanelEvent, Picture, PointerEvent, PointerPhase,
    Shape, Style, Tool, ToolContext, ToolKey, ToolSettings, ToolView, Widget,
};

use crate::{
    brush::{self, BrushSize},
    cancel,
};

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
    /// What erasing takes away: `None` every texture (All), else the slots
    /// in the mask (Chosen; empty until some are picked).
    erase_only: Option<u32>,
    /// The stroke in progress and its last dab.
    stroke: Option<(Point, terrain::Stroke)>,
    /// Shift is held (the next stroke does the other mode): the cursor
    /// shows it.
    shift: bool,
    /// The last pointer was a pen's eraser end (the brush shows erasing).
    eraser: bool,
    /// A plain colour as a picture, for the cursor's swatch.
    plain: RefCell<Option<(Color, Picture)>>,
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
            erase_only: None,
            stroke: None,
            shift: false,
            eraser: false,
            plain: RefCell::default(),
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
            Some((map, Target::Sheet(id))) if map == scene.id => match scene.paint(id) {
                // Moved down under all objects: the layer's own sheet.
                Some(p) if Self::under(scene, p.layer) == Some(id) => Target::Under(p.layer),
                Some(_) => Target::Sheet(id),
                None => Target::Ground,
            },
            _ => Target::Ground,
        }
    }

    /// The sheet under all objects of `layer`, if there is one.
    fn under(scene: &Scene, layer: LayerId) -> Option<PaintId> {
        scene
            .paints_on(layer)
            .find(|p| p.above.is_none())
            .map(|p| p.id)
    }

    /// The splat map painted, if it exists yet.
    fn surface(&self, scene: &Scene) -> Option<Surface> {
        match self.target(scene) {
            Target::Ground => Some(Surface::Ground),
            Target::Under(layer) => Self::under(scene, layer).map(Surface::Paint),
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
                spare: self.erase_only.map_or(0, |only| !only),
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
                .map(|()| "Added the texture – drag on the map to paint it".to_string())
                .map_err(|e| format!("Could not set the terrain texture: {e}"))
        });
        self.slot = slot.min(slot_count(cx.scene(), self.surface(cx.scene())) - 1);
    }

    /// Makes a sheet above the selected object and paints on it.
    fn new_sheet(&mut self, cx: &mut ToolContext) {
        let map = cx.scene().id;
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
                cx.say(
                    "New sheet above the selected object – pick a colour or texture, then paint",
                );
            }
            Err(e) => cx.say(format!("Could not make the sheet: {e}")),
        }
    }

    /// The brush on the map: a faint ring as far as it reaches, a ring
    /// where it covers fully (its edge fades in between) with the texture
    /// it paints at its side; dashed with a minus while it erases (Shift
    /// included).
    fn cursor(&self, view: &ToolView) -> Vec<Shape> {
        let Some(center) = self.size.cursor else {
            return vec![self.size.outline(view)];
        };
        let r = self.size.radius;
        // A pixel in grid units: marks keep their size at any zoom.
        let px = 1.0 / view.camera.zoom.max(1e-6);
        let soft = self.hardness < 0.97;
        // The fully covered part (a small ring at least, for a soft brush).
        let core = if soft { r * self.hardness.max(0.1) } else { r };
        let mut shapes = Vec::new();
        if soft {
            shapes.push(Shape::Circle {
                center,
                radius: r,
                style: Style::BrushEdge,
            });
        }
        let mark = Point::new(center.x + core * 0.707, center.y - core * 0.707);
        if self.erase != self.shift || self.eraser {
            const DASHES: usize = 24;
            let at = |a: f64| Point::new(center.x + core * a.cos(), center.y + core * a.sin());
            let step = std::f64::consts::TAU / (DASHES * 2) as f64;
            shapes.extend((0..DASHES).map(|i| {
                let a = (i * 2) as f64 * step;
                Shape::Line {
                    points: vec![at(a), at(a + step * 0.5), at(a + step)],
                    closed: false,
                    style: Style::Brush,
                }
            }));
            shapes.push(Shape::Circle {
                center: mark,
                radius: 8.0 * px,
                style: Style::Brush,
            });
            shapes.push(Shape::Line {
                points: vec![
                    Point::new(mark.x - 4.0 * px, mark.y),
                    Point::new(mark.x + 4.0 * px, mark.y),
                ],
                closed: false,
                style: Style::Brush,
            });
            return shapes;
        }
        shapes.push(Shape::Circle {
            center,
            radius: core,
            style: Style::Brush,
        });
        if let Some(picture) = self.swatch(view) {
            let side = 16.0 * px;
            shapes.push(Shape::Image {
                picture,
                at: mark,
                origin: Point::new(side / 2.0, side / 2.0),
                size: Point::new(side, side),
                rotation: 0.0,
            });
            // Framed like the ring, so it reads on any ground.
            let half = side / 2.0 + px;
            shapes.push(Shape::Rect {
                rect: Rect::spanning(
                    Point::new(mark.x - half, mark.y - half),
                    Point::new(mark.x + half, mark.y + half),
                ),
                style: Style::Brush,
            });
        }
        shapes
    }

    /// The chosen texture as a picture: its image, or its plain colour.
    fn swatch(&self, view: &ToolView) -> Option<Picture> {
        let surface = self.surface(view.scene)?;
        let terrain = view.scene.surface(surface)?;
        if let Some(asset) = terrain.slots.get(self.slot).cloned().flatten() {
            return view.assets.texture(&asset).map(Picture);
        }
        let color = terrain.colors.get(self.slot).copied().flatten()?;
        let mut plain = self.plain.borrow_mut();
        if plain.as_ref().is_none_or(|(c, _)| *c != color) {
            let image = DecodedImage {
                width: 2,
                height: 2,
                rgba: [color.r, color.g, color.b, 255].repeat(4),
            };
            *plain = Some((color, Picture(Arc::new(image))));
        }
        plain.as_ref().map(|(_, p)| p.clone())
    }

    /// Whether slot `slot` of `surface` has neither a texture nor a colour.
    fn slot_is_empty(scene: &Scene, surface: Option<Surface>, slot: usize) -> bool {
        surface.and_then(|s| scene.surface(s)).is_none_or(|t| {
            t.slots.get(slot).is_none_or(Option::is_none)
                && t.colors.get(slot).is_none_or(Option::is_none)
        })
    }

    /// The slot a picked texture or colour goes into: the chosen one while
    /// it is empty (or Add is chosen), else a new one at the end.
    fn slot_to_fill(&self, scene: &Scene) -> usize {
        let surface = self.surface(scene);
        let count = slot_count(scene, surface);
        if self.slot >= count || Self::slot_is_empty(scene, surface, self.slot) {
            self.slot.min(count)
        } else {
            count
        }
    }

    /// Picks slot `slot` in Erase's Chosen set, or takes it out; choosing
    /// every slot is All again.
    fn toggle_erased(&mut self, slot: usize, count: usize) {
        let every = if count >= 32 {
            u32::MAX
        } else {
            (1u32 << count) - 1
        };
        let bit = 1u32 << slot.min(31);
        let mask = self.erase_only.unwrap_or(every) ^ bit;
        self.erase_only = (mask & every != every).then_some(mask);
    }

    /// The entries of the Paint on menu: the ground, then per layer (top
    /// first) its sheet under its objects and its sheets above objects.
    fn entries(scene: &Scene, assets: &dyn AssetLookup) -> Vec<(String, Target)> {
        let mut out = vec![("The ground".to_string(), Target::Ground)];
        for layer in scene.layers.iter().rev() {
            out.push((
                format!("“{}”: under its objects", layer.name),
                Target::Under(layer.id),
            ));
            let under = Self::under(scene, layer.id);
            for (_, p) in terrain::sheets_all(scene, layer.id) {
                if Some(p.id) == under {
                    continue;
                }
                let Some(object) = p.above.and_then(|a| scene.object(a)) else {
                    out.push((
                        format!("“{}”: another sheet under its objects", layer.name),
                        Target::Sheet(p.id),
                    ));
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
        "Drag to paint the chosen texture, Shift-drag to erase (or the other way round in Erase). A library click adds a texture. [ and ] change the brush size."
    }
    fn touch_hint(&self) -> &str {
        "Drag to paint the chosen texture, or to erase with Erase chosen; a pen's held button does the other of the two, its eraser end erases. Tapping a texture in the Library adds it. The Size slider changes the brush."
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
            return cancel(cx);
        }
        self.size.key(key)
    }

    fn pointer(&mut self, cx: &mut ToolContext, event: &PointerEvent) {
        self.size.cursor = Some(event.world);
        self.shift = event.modifiers.shift;
        self.eraser = event.is_eraser();
        match event.phase {
            PointerPhase::Press => {
                // Shift does the other mode for this drag; a pen's eraser
                // end always erases (ADR-0103).
                let erase = self.erase != event.modifiers.shift || event.is_eraser();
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
                if erase && self.erase_only == Some(0) {
                    let _ = cx.editor.rollback_transaction();
                    cx.say("Choose at least one texture to erase");
                    return;
                }
                if !erase && self.slot >= slot_count(cx.scene(), Some(surface)) {
                    let _ = cx.editor.rollback_transaction();
                    cx.say(cx.view().says(
                        "Click a texture in the library first, or pick one to paint with",
                        "Tap a texture in the Library first, or pick one to paint with",
                    ));
                    return;
                }
                let mut stroke = self.stroke(surface, erase);
                // The slider is the most; a pen paints with its pressure.
                stroke.set_strength(self.strength * event.strength());
                Self::dab(cx, &mut stroke, event.world);
                self.stroke = Some((event.world, stroke));
            }
            PointerPhase::Drag => {
                if let Some((last, mut stroke)) = self.stroke.take() {
                    stroke.set_strength(self.strength * event.strength());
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
                        cx.view().says(
                            "Painted terrain – Shift-drag erases",
                            "Painted terrain – choose Erase, or hold the pen's button, to erase",
                        )
                    });
                }
            }
            PointerPhase::Hover => {}
        }
    }

    fn overlay(&self, view: &ToolView) -> Vec<Shape> {
        let mut shapes = self.cursor(view);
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
        let slot = self.slot_to_fill(cx.scene());
        self.edit(cx, "terrain colour", |cx, surface| {
            terrain::set_slot_color(cx.editor, surface, slot, color)
                .map(|()| format!("Plain {} – drag on the map to paint it", color.to_hex()))
                .map_err(|e| format!("Could not set the colour: {e}"))
        });
        self.slot = slot;
        self.erase = false;
        Handled::Yes
    }

    // A clicked asset adds a texture (or picks it if it's there already);
    // an empty chosen slot takes it. Dropping one on a texture replaces it.
    fn asset_picked(&mut self, cx: &mut ToolContext, asset: &ContentHash) -> Handled {
        let surface = self.surface(cx.scene());
        let existing = surface
            .and_then(|s| cx.scene().surface(s))
            .and_then(|t| t.slots.iter().position(|a| a.as_ref() == Some(asset)));
        if let Some(slot) = existing {
            self.slot = slot;
            cx.say("Picked that texture – drag on the map to paint it");
        } else {
            let slot = self.slot_to_fill(cx.scene());
            self.assign(cx, slot, asset.clone());
        }
        self.erase = false;
        Handled::Yes
    }

    // The chosen texture's plain colour; a texture has none.
    fn color_shown(&self, view: &ToolView) -> Option<SelectionColor> {
        let color = self
            .surface(view.scene)
            .and_then(|s| view.scene.surface(s))
            .and_then(|t| t.colors.get(self.slot).copied().flatten());
        Some(color.map_or(SelectionColor::Nothing, |c| SelectionColor::One(Some(c))))
    }

    fn color_target(&self, view: &ToolView) -> Option<String> {
        let count = slot_count(view.scene, self.surface(view.scene));
        Some(
            if self.slot < count
                && !Self::slot_is_empty(view.scene, self.surface(view.scene), self.slot)
            {
                "A colour adds it as a plain texture".into()
            } else {
                "A colour fills the chosen texture plainly".into()
            },
        )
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
        let erasing = self.erase;
        let erased = |i: usize| self.erase_only.is_none_or(|m| i < 32 && m & (1 << i) != 0);
        // A slot as an entry: its texture, or its plain colour.
        let entry = |i: usize, asset: &Option<ContentHash>, color: &Option<Color>| {
            let plain = color.filter(|_| asset.is_none());
            AssetItem {
                asset: asset.clone(),
                caption: if i == 0 && ground {
                    "Background · under everything".into()
                } else {
                    String::new()
                },
                empty: match plain {
                    Some(c) => c.to_hex(),
                    None => "Empty".into(),
                },
                selected: if erasing { erased(i) } else { i == self.slot },
                color: plain,
                adds: false,
            }
        };
        // On the ground the first slot is the background, a row of its own.
        let first = usize::from(ground);
        let mut tiles: Vec<AssetItem> = (first..count)
            .map(|i| entry(i, &slots[i], &colors[i]))
            .collect();
        if count < MAX_SLOTS && !erasing {
            tiles.push(AssetItem {
                empty: "Add".into(),
                selected: self.slot >= count,
                adds: true,
                ..AssetItem::default()
            });
        }
        let mut widgets = vec![
            Widget::Choice {
                id: "mode".into(),
                label: String::new(),
                options: vec!["Paint".into(), "Erase".into()],
                selected: usize::from(erasing),
            },
            Widget::Hint(
                view.says(
                    "Hold Shift to do the other for one stroke",
                    "A pen's held button does the other for one stroke",
                )
                .into(),
            ),
            self.size.slider(view),
            Widget::Row(vec![
                Widget::Slider {
                    id: "hardness".into(),
                    label: format!("Edge: {:.0} % hard", self.hardness * 100.0),
                    min: 0.0,
                    max: 1.0,
                    value: self.hardness,
                },
                Widget::Slider {
                    id: "strength".into(),
                    label: format!("Strength: {:.0} %", self.strength * 100.0),
                    min: STRENGTH.0,
                    max: STRENGTH.1,
                    value: self.strength,
                },
            ]),
        ];
        widgets.push(if erasing {
            Widget::Choice {
                id: "erase-what".into(),
                label: "WHAT TO ERASE".into(),
                options: vec!["All".into(), "Chosen".into()],
                selected: usize::from(self.erase_only.is_some()),
            }
        } else {
            Widget::Caption("Textures".into())
        });
        if ground {
            widgets.push(Widget::Assets {
                id: "background".into(),
                items: vec![entry(0, &slots[0], &colors[0])],
                empty: String::new(),
                removable: false,
                drops: Drops::Items,
            });
        }
        widgets.push(Widget::Swatches {
            id: "slots".into(),
            items: tiles,
            removable: !erasing,
            drops: if erasing { Drops::None } else { Drops::Items },
        });
        let hint = match self.erase_only {
            _ if !erasing => view
                .says(
                    "A library click adds a texture · drop one on a texture to replace it",
                    "Tapping a texture in the Library adds it; Replace… swaps the chosen one",
                )
                .to_string(),
            None => view
                .says(
                    "Every texture: transparent under the brush · click one to leave it",
                    "Every texture: transparent under the brush · tap one to leave it",
                )
                .into(),
            Some(0) => "Choose at least one texture to erase".into(),
            Some(mask) => {
                let n = mask.count_ones();
                let what = if n == 1 { "it" } else { "them" };
                if ground && mask & 1 == 0 {
                    format!("Erases {what}; the others fill in, else the background")
                } else {
                    format!("Erases {what}; the others fill in, else transparent")
                }
            }
        };
        widgets.push(Widget::Hint(hint));
        let mut panel = Panel::new(widgets);
        // Where it paints, at the bottom: the ground or a sheet.
        let entries = Self::entries(view.scene, view.assets);
        let chosen = entries.iter().position(|(_, t)| *t == target).unwrap_or(0);
        let mut options: Vec<String> = entries.into_iter().map(|(name, _)| name).collect();
        options.push("New sheet above the selection…".into());
        let mut footer = vec![
            Widget::Caption("Painting on".into()),
            Widget::Menu {
                id: "surface".into(),
                options,
                selected: chosen,
            },
        ];
        if !ground {
            footer.extend([
                Widget::Hint(
                    "Transparent where unpainted; Up and Down move it past one object of its layer."
                        .into(),
                ),
                Widget::Button {
                    id: "sheet-up".into(),
                    label: "Up one object".into(),
                    enabled: surface.is_some(),
                },
                Widget::Button {
                    id: "sheet-down".into(),
                    label: "Down one object".into(),
                    enabled: matches!(target, Target::Sheet(_)),
                },
                Widget::Button {
                    id: "remove-sheet".into(),
                    label: "Remove this sheet".into(),
                    enabled: surface.and_then(|s| view.scene.surface(s)).is_some(),
                },
            ]);
        }
        panel.footer(footer);
        panel
    }

    fn panel_event(&mut self, cx: &mut ToolContext, event: &PanelEvent) {
        let surface = self.surface(cx.scene());
        let map = cx.scene().id;
        // On the ground the grid starts at the second slot (the first is
        // the background, a row of its own).
        let first = usize::from(self.target(cx.scene()) == Target::Ground);
        match event {
            PanelEvent::Menu { id, index } if id == "surface" => {
                let entries = Self::entries(cx.scene(), cx.assets);
                if let Some((name, target)) = entries.get(*index) {
                    self.target = Some((map, *target));
                    self.slot = 0;
                    self.erase_only = None;
                    cx.say(format!("Painting on {name}"));
                } else {
                    self.new_sheet(cx);
                }
            }
            PanelEvent::Menu { id, index } if id == "erase-what" => {
                self.erase_only = (*index == 1).then_some(0);
                cx.say(if *index == 1 {
                    cx.view()
                        .says("Click the textures to erase", "Tap the textures to erase")
                } else {
                    "Erases every texture"
                });
            }
            PanelEvent::ListPick { id, .. } if id == "background" => {
                if self.erase {
                    self.toggle_erased(0, slot_count(cx.scene(), surface));
                } else {
                    self.slot = 0;
                }
            }
            PanelEvent::Drop {
                id,
                index: Some(0),
                asset,
            } if id == "background" => {
                self.assign(cx, 0, asset.clone());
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
            PanelEvent::ListPick { id, index } if id == "slots" => {
                let count = slot_count(cx.scene(), surface);
                let slot = (index + first).min(count);
                if !self.erase {
                    self.slot = slot;
                } else if slot < count {
                    self.toggle_erased(slot, count);
                }
            }
            PanelEvent::Remove { id, index } if id == "slots" => {
                let index = &(index + first);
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
                                "Removed the texture – where it was, the background shows"
                                    .to_string()
                            }
                            Surface::Paint(_) => {
                                "Removed the texture and what it painted".to_string()
                            }
                        }
                    }
                    Err(_) => "The last texture stays".to_string(),
                };
                cx.say(message);
            }
            PanelEvent::Menu { id, index } if id == "mode" => {
                self.erase = *index == 1;
                self.erase_only = None;
                cx.say(if self.erase {
                    "Drag to erase: the terrain gets transparent, lower levels show through in VTTs"
                } else {
                    "Drag to paint the chosen texture"
                });
            }
            PanelEvent::Button { id } if id == "remove-sheet" => {
                let Some(Surface::Paint(sheet)) = surface else {
                    return;
                };
                let message = match terrain::remove_paint(cx.editor, sheet) {
                    Ok(true) => {
                        self.target = None;
                        "Removed the paint sheet"
                    }
                    Ok(false) => "There is no such sheet",
                    Err(_) => "Could not remove the sheet",
                };
                cx.say(message);
            }
            PanelEvent::Drop {
                id,
                index: Some(slot),
                asset,
            } if id == "slots" && slot + first <= slot_count(cx.scene(), surface) => {
                self.assign(cx, slot + first, asset.clone());
            }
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
    use mapsloth_plugin_api::PointerKind;

    use crate::testing::Harness;

    fn texture(c: char) -> ContentHash {
        ContentHash::parse(&format!("sha256-{}", c.to_string().repeat(64))).unwrap()
    }

    #[test]
    fn the_eraser_makes_terrain_transparent() {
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
    }

    #[test]
    fn a_dropped_texture_fills_the_slot_and_a_stroke_paints_it_in_one_step() {
        let mut h = Harness::new();
        let mut tool = TerrainTool::default();
        h.panel_event(
            &mut tool,
            PanelEvent::Drop {
                id: "slots".into(),
                // The background has its own row: the grid holds only Add.
                index: Some(0),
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
    fn a_pen_paints_with_its_pressure_and_its_eraser_end_erases() {
        let painted = |pressure: Option<f32>| {
            let mut h = Harness::new();
            let mut tool = TerrainTool::default();
            h.panel_event(
                &mut tool,
                PanelEvent::Drop {
                    id: "slots".into(),
                    index: Some(0),
                    asset: texture('b'),
                },
            );
            h.kind = PointerKind::Pen;
            h.pressure = pressure;
            h.drag_from(&mut tool, (5.0, 5.0), (8.0, 5.0));
            let w = weights_at(h.scene().terrain.as_ref().unwrap(), Point::new(6.5, 5.0))[1];
            (h, tool, w)
        };
        let (_, _, full) = painted(None);
        let (_, _, light) = painted(Some(0.3));
        assert!(
            light > 0.0 && light < full * 0.6,
            "light {light}, full {full}"
        );
        let (mut h, mut tool, _) = painted(Some(1.0));
        h.kind = PointerKind::Eraser;
        for _ in 0..4 {
            h.drag_from(&mut tool, (4.0, 5.0), (9.0, 5.0));
        }
        let w = weights_at(h.scene().terrain.as_ref().unwrap(), Point::new(6.5, 5.0))[1];
        assert!(w < 0.05, "the eraser end erased: {w}");
    }

    #[test]
    fn a_palette_colour_paints_the_chosen_slot_plainly() {
        let mut h = Harness::new();
        let mut tool = TerrainTool::default();
        // Add (the grid's first tile: the background has its own row),
        // then a colour.
        h.panel_event(
            &mut tool,
            PanelEvent::ListPick {
                id: "slots".into(),
                index: 0,
            },
        );
        let sand = Color::rgb(220, 200, 140);
        assert_eq!(tool.color_picked(&mut h.cx(), Some(sand)), Handled::Yes);
        let t = h.scene().terrain.as_ref().unwrap();
        assert_eq!((t.slot_count(), t.colors[1]), (2, Some(sand)));
        let marked = |h: &Harness, tool: &TerrainTool| tool.color_shown(&h.view());
        let one = Some(SelectionColor::One(Some(sand)));
        assert_eq!(marked(&h, &tool), one, "the palette marks it");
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
        // Each drop lands on Add (grid tile i is slot i + 1).
        assert_eq!(h.scene().terrain.as_ref().unwrap().slot_count(), 7);
        let panel = h.panel(&tool);
        let entries = panel
            .widgets
            .iter()
            .find_map(|w| match w {
                Widget::Swatches { items, .. } => Some(items.clone()),
                _ => None,
            })
            .unwrap();
        assert_eq!(entries.len(), 7, "six textures and Add");
        assert!(
            entries[6].adds && entries[..6].iter().all(|e| !e.adds),
            "Add is the \"+\" tile"
        );
        h.panel_event(
            &mut tool,
            PanelEvent::Remove {
                id: "slots".into(),
                index: 2,
            },
        );
        assert_eq!(h.scene().terrain.as_ref().unwrap().slot_count(), 6);
    }

    /// Three textures painted side by side: b everywhere, then c and d.
    fn three_textures(h: &mut Harness, tool: &mut TerrainTool) {
        for c in ['b', 'c', 'd'] {
            tool.asset_picked(&mut h.cx(), &texture(c));
        }
        h.panel_event(
            tool,
            PanelEvent::Slider {
                id: "strength".into(),
                value: 1.0,
            },
        );
        tool.slot = 0;
        h.drag_from(tool, (0.5, 5.0), (12.0, 5.0));
        tool.slot = 1;
        h.drag_from(tool, (3.0, 5.0), (4.0, 5.0));
    }

    fn pick(h: &mut Harness, tool: &mut TerrainTool, id: &str, index: usize) {
        h.panel_event(
            tool,
            PanelEvent::ListPick {
                id: id.into(),
                index,
            },
        );
    }

    #[test]
    fn erase_starts_with_all_and_chosen_follows_the_picks() {
        let mut h = Harness::new();
        let mut tool = TerrainTool::default();
        three_textures(&mut h, &mut tool);
        let mode = |h: &mut Harness, tool: &mut TerrainTool, id: &str, index| {
            h.panel_event(
                tool,
                PanelEvent::Menu {
                    id: id.into(),
                    index,
                },
            );
        };
        mode(&mut h, &mut tool, "mode", 1);
        assert_eq!(tool.erase_only, None, "Erase starts with All");
        // Leaving one out makes it Chosen with the others.
        pick(&mut h, &mut tool, "slots", 0);
        assert_eq!(tool.erase_only, Some(0b101));
        // Choosing it again is All.
        pick(&mut h, &mut tool, "slots", 0);
        assert_eq!(tool.erase_only, None);
        // Chosen starts empty: nothing is erased until one is picked.
        mode(&mut h, &mut tool, "erase-what", 1);
        assert_eq!(tool.erase_only, Some(0));
        let before = h.scene().terrain.clone();
        h.drag_from(&mut tool, (3.0, 5.0), (4.0, 5.0));
        assert_eq!(h.scene().terrain, before, "nothing chosen, nothing erased");
        pick(&mut h, &mut tool, "background", 0);
        pick(&mut h, &mut tool, "slots", 0);
        pick(&mut h, &mut tool, "slots", 1);
        assert_eq!(tool.erase_only, None, "every one chosen is All");
    }

    #[test]
    fn erasing_one_texture_lets_the_background_show() {
        let mut h = Harness::new();
        let mut tool = TerrainTool::default();
        three_textures(&mut h, &mut tool);
        h.panel_event(
            &mut tool,
            PanelEvent::Menu {
                id: "mode".into(),
                index: 1,
            },
        );
        h.panel_event(
            &mut tool,
            PanelEvent::Menu {
                id: "erase-what".into(),
                index: 1,
            },
        );
        pick(&mut h, &mut tool, "slots", 0);
        h.drag_from(&mut tool, (3.0, 5.0), (4.0, 5.0));
        let w = weights_at(h.scene().terrain.as_ref().unwrap(), Point::new(3.5, 5.0));
        assert!(w[1] < 0.05, "c is gone: {w:?}");
        assert!(
            w[0] > 0.95,
            "the background shows, nothing transparent: {w:?}"
        );
    }

    #[test]
    fn the_cursor_shows_the_texture_or_a_dashed_ring_for_erase() {
        let mut h = Harness::new();
        let mut tool = TerrainTool::default();
        let sand = Color::rgb(220, 200, 140);
        assert_eq!(tool.color_picked(&mut h.cx(), Some(sand)), Handled::Yes);
        tool.size.cursor = Some(Point::new(5.0, 5.0));
        let shapes = tool.overlay(&h.view());
        assert!(
            matches!(
                shapes.as_slice(),
                [
                    Shape::Circle {
                        style: Style::BrushEdge,
                        ..
                    },
                    Shape::Circle {
                        style: Style::Brush,
                        ..
                    },
                    Shape::Image { .. },
                    Shape::Rect { .. }
                ]
            ),
            "the reach, the fully covered ring and the framed swatch: {shapes:?}"
        );
        tool.erase = true;
        let shapes = tool.overlay(&h.view());
        let dashes = shapes
            .iter()
            .filter(|s| matches!(s, Shape::Line { closed: false, .. }))
            .count();
        assert!(dashes > 20, "a dashed ring and a minus: {dashes}");
        assert!(
            matches!(
                shapes.first(),
                Some(Shape::Circle {
                    style: Style::BrushEdge,
                    ..
                })
            ),
            "the reach shows while erasing too"
        );
    }

    #[test]
    fn a_library_click_adds_a_texture_or_picks_the_one_there() {
        let mut h = Harness::new();
        let mut tool = TerrainTool::default();
        let slots = |h: &Harness| h.scene().terrain.as_ref().unwrap().slots.clone();
        // The empty background takes the first one.
        tool.asset_picked(&mut h.cx(), &texture('b'));
        assert_eq!(slots(&h), [Some(texture('b'))]);
        // The next ones are added, not put over the chosen texture.
        tool.asset_picked(&mut h.cx(), &texture('c'));
        tool.asset_picked(&mut h.cx(), &texture('d'));
        assert_eq!(
            slots(&h),
            [Some(texture('b')), Some(texture('c')), Some(texture('d'))]
        );
        assert_eq!(tool.slot, 2, "the added one is chosen");
        // One already there is picked.
        tool.asset_picked(&mut h.cx(), &texture('c'));
        assert_eq!((slots(&h).len(), tool.slot), (3, 1));
        // A drop on a texture replaces it (grid tile 0 is slot 1).
        h.panel_event(
            &mut tool,
            PanelEvent::Drop {
                id: "slots".into(),
                index: Some(0),
                asset: texture('e'),
            },
        );
        assert_eq!(slots(&h)[1], Some(texture('e')));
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
                id: "remove-sheet".into(),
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
        // The surface menu's last entry makes a sheet above the selection.
        let entries = TerrainTool::entries(h.scene(), h.view().assets);
        h.panel_event(
            &mut tool,
            PanelEvent::Menu {
                id: "surface".into(),
                index: entries.len(),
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

    #[test]
    fn a_sheet_moved_under_all_objects_is_still_shown_as_the_one_painted() {
        let mut h = Harness::new();
        let mut tool = TerrainTool::default();
        let a = place_object(
            &mut h.editor,
            &mut h.ids,
            LayerId(1),
            texture('a'),
            Transform::at(Point::new(2.0, 2.0)),
            Default::default(),
        )
        .unwrap();
        let painted_on = |h: &Harness, tool: &TerrainTool| {
            let menu = h.panel(tool).widgets.into_iter().find_map(|w| match w {
                Widget::Menu {
                    id,
                    options,
                    selected,
                } if id == "surface" => Some(options[selected].clone()),
                _ => None,
            });
            menu.expect("the menu")
        };
        // Two sheets above the object, both moved down under it.
        for expected in [": under its objects", ": another sheet under its objects"] {
            h.selection.set([a]);
            let index = TerrainTool::entries(h.scene(), h.view().assets).len();
            let id = "surface".into();
            h.panel_event(&mut tool, PanelEvent::Menu { id, index });
            assert!(painted_on(&h, &tool).contains("above"));
            let id = "sheet-down".into();
            h.panel_event(&mut tool, PanelEvent::Button { id });
            assert!(h.scene().paints.iter().all(|p| p.above.is_none()));
            let shown = painted_on(&h, &tool);
            assert!(shown.ends_with(expected), "{shown}");
        }
    }
}
