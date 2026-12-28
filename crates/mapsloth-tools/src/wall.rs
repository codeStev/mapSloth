//! The Wall tool: draw walls point by point, snapping to the grid and to
//! other walls (new walls join the walls they touch); the panel sets what
//! new walls, or the selected wall, block and the wall texture they are
//! drawn with (ADR-0042; a slot like the Path tool's, empty = logical only).

use mapsloth_application::{
    limits,
    selection::Element,
    walls::{self, WallLook, WallSnap},
};
use mapsloth_domain::{
    geometry::Point,
    id::LevelId,
    scene::{ContentHash, Scene},
    wall::{Blocking, OneWay, Proximity, ProximityMode, Wall},
};
use mapsloth_plugin_api::{
    Click, Cursor, Handled, Modifiers, Panel, PanelEvent, PointerEvent, PointerPhase, Shape, Style,
    Tool, ToolContext, ToolKey, ToolSettings, ToolView, Widget,
};

use crate::{brush, same, slot, unit};

/// What an empty wall texture slot says.
const NO_TEXTURE: &str = "None – logical walls only";

/// How close (logical pixels) points snap to walls and clicks hit them.
pub const WALL_REACH: f64 = 8.0;

/// Blocking presets in menu order.
const PRESETS: [(Blocking, &str); 4] = [
    (Blocking::WALL, "Wall"),
    (Blocking::TERRAIN, "Terrain wall"),
    (Blocking::INVISIBLE, "Invisible wall"),
    (Blocking::ETHEREAL, "Ethereal wall"),
];

/// Draws walls.
#[derive(Debug, Default)]
pub struct WallTool {
    /// Points drawn so far.
    draft: Vec<WallSnap>,
    /// What new walls block (index into [`PRESETS`]).
    preset: usize,
    click: Option<Click>,
    /// The cursor over the map and the modifiers held there.
    cursor: Option<(Point, Modifiers)>,
    /// How new walls are drawn (no texture: logical only).
    look: WallLook,
    /// The level `look` was chosen on; on another one new walls look like
    /// the ones there (ADR-0133).
    level: Option<LevelId>,
    /// The thickness slider is moving a selected wall (an open transaction).
    thickening: bool,
}

/// The shadow menu's entries: off, on.
const SHADOWS: [&str; 2] = ["No shadow", "Soft shadow"];

fn shadow_menu(id: &str, on: bool) -> Widget {
    Widget::Menu {
        id: id.into(),
        options: SHADOWS.map(String::from).to_vec(),
        selected: usize::from(on),
    }
}

/// Range of the Thickness slider, in grid cells.
const THICKNESS: (f64, f64) = (0.05, 1.5);
/// The thickest wall that may be typed, in grid cells.
const THICKNESS_LIMIT: f64 = limits::MAX_WALL_THICKNESS;

/// `world` snapped for walls (Ctrl: grid snapping off, walls still attract).
fn wall_point(view: &ToolView, world: Point, modifiers: Modifiers) -> WallSnap {
    let mode = view.snap(modifiers).mode;
    walls::snap_wall_point(view.scene, world, view.reach(WALL_REACH), mode, &[])
}

impl WallTool {
    /// How new walls on the current level of `scene` are drawn.
    fn look(&self, scene: &Scene) -> WallLook {
        if self.level == Some(scene.level.id) {
            return self.look.clone();
        }
        walls::level_look(scene).unwrap_or_else(|| self.look.clone())
    }

    /// Changes how new walls on the current level are drawn.
    fn set_look(&mut self, scene: &Scene, edit: impl FnOnce(&mut WallLook)) {
        self.look = self.look(scene);
        self.level = Some(scene.level.id);
        edit(&mut self.look);
    }

    /// Turns the points drawn so far into a wall; it stays selected, so the
    /// panel's Selected wall section edits it.
    fn finish(&mut self, cx: &mut ToolContext) {
        let points = std::mem::take(&mut self.draft);
        if points.len() < 2 {
            cx.say("A wall needs at least two points");
            return;
        }
        let blocks = PRESETS[self.preset].0;
        let look = self.look(cx.editor.scene());
        let message = match walls::add_styled_wall(cx.editor, cx.ids, &points, blocks, look) {
            Ok(id) => {
                cx.selection.set_wall(Some(id));
                "Wall added – keep drawing for the next one".to_string()
            }
            Err(e) => format!("Could not add the wall: {e}"),
        };
        cx.say(message);
    }

    /// Puts `texture` into the slot for new walls.
    fn set_texture(&mut self, cx: &mut ToolContext, texture: Option<ContentHash>) {
        cx.say(if texture.is_some() {
            "New walls are drawn with this texture"
        } else {
            "New walls are logical only (not drawn)"
        });
        self.set_look(cx.editor.scene(), |look| look.style = texture);
    }

    /// Draws the selected wall with `texture`.
    fn set_selected_texture(cx: &mut ToolContext, texture: Option<ContentHash>) {
        let Some(wall) = cx.selection.wall() else {
            return;
        };
        let result = walls::set_style(cx.editor, wall, texture.clone());
        cx.say(match (result, texture.is_some()) {
            (Ok(()), true) => "The selected wall is drawn with this texture".to_string(),
            (Ok(()), false) => "The selected wall is logical only (not drawn)".to_string(),
            (Err(e), _) => format!("Could not change the wall: {e}"),
        });
    }

    /// The selected wall's thickness slider moved (one undo step per drag).
    fn set_selected_thickness(&mut self, cx: &mut ToolContext, value: f64) {
        let Some(wall) = cx.selection.wall() else {
            return;
        };
        if !self.thickening {
            cx.editor.begin_transaction("change wall thickness");
            self.thickening = true;
        }
        let value = value.clamp(THICKNESS.0, THICKNESS_LIMIT);
        if let Err(e) = walls::set_thickness(cx.editor, wall, Some(value)) {
            cx.say(format!("Could not change the wall: {e}"));
        }
    }

    /// Ends a thickness drag on the selected wall.
    fn finish_thickness(&mut self, cx: &mut ToolContext) {
        if std::mem::take(&mut self.thickening) {
            cx.editor.commit_transaction();
        }
    }

    /// A click: adds a point; the last point again finishes the wall, the
    /// first point closes it into a loop.
    fn click(&mut self, cx: &mut ToolContext, event: &PointerEvent) {
        let view = cx.view();
        let next = wall_point(&view, event.world, event.modifiers);
        // On the point as seen, or where snapping puts the click on it.
        let near = |p: Point| {
            let q = view.to_screen(p);
            q.distance(event.screen) <= view.pixels(WALL_REACH) || same(p, next.point())
        };
        let long = self.draft.len() >= 2;
        if long && self.draft.last().is_some_and(|w| near(w.point())) {
            self.finish(cx);
            return;
        }
        if let Some(first) = self.draft.first().copied()
            && long
            && near(first.point())
        {
            self.draft.push(WallSnap::Vertex(first.point()));
            self.finish(cx);
            return;
        }
        self.draft.push(next);
        let n = self.draft.len();
        cx.say(if cx.touch {
            format!("{n} points – tap the last point again or Done to finish, Undo point takes a point back, Cancel stops")
        } else {
            format!("{n} points – click the last point again or press Enter to finish, Backspace takes a point back, Esc cancels")
        });
    }
}

/// The thickness widget: `own` thickness (`None`: the texture's height,
/// `texture_height`) in the grid's unit, with cells.
fn thickness_widget(
    view: &ToolView,
    id: &str,
    own: Option<f64>,
    texture_height: Option<f64>,
) -> Widget {
    let thickness = own.or(texture_height).unwrap_or(0.25);
    let cell = view.scene.grid.cell_size;
    Widget::Number {
        id: id.into(),
        label: "Thickness".into(),
        min: THICKNESS.0,
        max: THICKNESS.1,
        limit: THICKNESS_LIMIT,
        value: thickness,
        scale: cell,
        unit: format!(
            "{} · {:.2} cells{}",
            unit(view.scene),
            thickness,
            if own.is_none() {
                " – the texture's"
            } else {
                ""
            }
        ),
    }
}

/// The one-way and proximity menus' entries for a setting from the file
/// MapSloth doesn't know (ADR-0089).
const KEPT_SETTING_SIDE: usize = 2;
const KEPT_SETTING_PROXIMITY: usize = 3;

/// Proximity distance a wall starts with, in cells (ADR-0083).
const PROXIMITY_DISTANCE: f64 = 2.0;

/// The selected wall's one-way and proximity controls (ADR-0083), each
/// with a setting from the file MapSloth doesn't know last (ADR-0089).
fn sense_widgets(view: &ToolView, wall: &Wall) -> Vec<Widget> {
    let kept_side = wall.opaque.unknown(Wall::ONE_WAY);
    let kept_proximity = wall.opaque.unknown(Wall::PROXIMITY);
    let mut out = vec![Widget::Choice {
        id: "sel-oneway".into(),
        label: "BLOCKS".into(),
        options: ["From both sides".to_string(), "From one side".to_string()]
            .into_iter()
            .chain(kept_side.map(|k| format!("“{k}” (from the file)")))
            .collect(),
        selected: if wall.one_way.is_some() {
            1
        } else if kept_side.is_some() {
            KEPT_SETTING_SIDE
        } else {
            0
        },
    }];
    if wall.one_way.is_some() {
        out.push(Widget::Button {
            id: "sel-flip".into(),
            label: "Block from the other side".into(),
            enabled: true,
        });
        out.push(Widget::Hint(
            "The arrow on the map points to the side it blocks from.".into(),
        ));
    }
    out.push(Widget::Menu {
        id: "sel-proximity".into(),
        options: [
            "Sight and light: always blocked".to_string(),
            "Sight and light: pass up close".to_string(),
            "Sight and light: pass from afar".to_string(),
        ]
        .into_iter()
        .chain(kept_proximity.map(|k| format!("Sight and light: {k} (from the file)")))
        .collect(),
        selected: match wall.proximity.map(|p| p.mode) {
            None if kept_proximity.is_some() => KEPT_SETTING_PROXIMITY,
            None => 0,
            Some(ProximityMode::Near) => 1,
            Some(ProximityMode::Far) => 2,
        },
    });
    if let Some(p) = wall.proximity {
        out.push(Widget::Number {
            id: "sel-proximity-distance".into(),
            label: "Distance".into(),
            min: 0.5,
            max: 20.0,
            limit: 200.0,
            value: p.distance,
            scale: view.scene.grid.cell_size,
            unit: format!("{} · {:.1} cells", unit(view.scene), p.distance),
        });
    }
    out
}

impl WallTool {
    /// Changes the selected wall's one-way side and proximity (one undo
    /// step each).
    fn edit_senses(cx: &mut ToolContext, f: impl FnOnce(&mut Wall)) {
        let Some(id) = cx.selection.wall() else {
            return;
        };
        let result = walls::set_senses(cx.editor, id, f);
        cx.say(match result {
            Ok(()) => "Wall changed".to_string(),
            Err(e) => format!("Could not change the wall: {e}"),
        });
    }
}

impl Tool for WallTool {
    fn drafting(&self) -> bool {
        !self.draft.is_empty()
    }

    fn id(&self) -> &str {
        "mapsloth.wall"
    }

    fn name(&self) -> &str {
        "Wall"
    }

    fn shortcut(&self) -> Option<char> {
        Some('w')
    }

    fn group(&self) -> &str {
        "structure"
    }

    fn asset_category(&self) -> &str {
        "walls"
    }

    fn icon(&self) -> &str {
        "M3 6h18v12H3zM3 12h18M9 6v6M15 12v6"
    }

    fn hint(&self) -> &str {
        "Click wall points; click the last point again or press Enter to finish, the first point to close a room; Backspace takes a point back, Esc cancels. Points snap to the grid and to other walls (Ctrl: grid snapping off, walls still attract); walls join the walls they touch. Click a wall texture to draw new walls with it."
    }
    fn touch_hint(&self) -> &str {
        "Tap wall points; tap the last point again or Done to finish, the first point to close a room; Undo point takes a point back, Cancel stops. Points snap to the grid and to other walls; walls join the walls they touch. Tap a wall texture in the Library to draw new walls with it."
    }

    fn cursor(&self) -> Cursor {
        Cursor::Crosshair
    }

    fn inspects(&self, element: Element) -> bool {
        matches!(element, Element::Wall(_))
    }

    fn leave(&mut self, cx: &mut ToolContext) {
        if self.draft.len() >= 2 {
            self.finish(cx);
        }
    }

    fn deactivate(&mut self, cx: &mut ToolContext) {
        self.finish_thickness(cx);
        self.draft.clear();
        self.click = None;
        self.cursor = None;
    }

    fn key(&mut self, cx: &mut ToolContext, key: ToolKey) -> Handled {
        match key {
            ToolKey::Enter if !self.draft.is_empty() => {
                self.finish(cx);
                Handled::Yes
            }
            ToolKey::Escape if !self.draft.is_empty() => {
                self.draft.clear();
                cx.say("Wall cancelled");
                Handled::Yes
            }
            ToolKey::Delete if !self.draft.is_empty() => {
                self.draft.pop();
                cx.say(match self.draft.len() {
                    0 => "Wall cancelled".to_string(),
                    n => format!("Took a point back – {n} left"),
                });
                Handled::Yes
            }
            _ => Handled::No,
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
                    self.click(cx, event);
                }
            }
            PointerPhase::Hover => {}
        }
    }

    fn overlay(&self, view: &ToolView) -> Vec<Shape> {
        if self.draft.is_empty() {
            return Vec::new();
        }
        let points: Vec<Point> = self.draft.iter().map(|w| w.point()).collect();
        let mut shapes = vec![
            Shape::Line {
                points: points.clone(),
                closed: false,
                style: Style::Draft,
            },
            Shape::Dots {
                points: points.clone(),
                style: Style::Draft,
            },
        ];
        if let (Some(last), Some((cursor, modifiers))) = (points.last(), self.cursor) {
            shapes.push(Shape::Line {
                points: vec![*last, wall_point(view, cursor, modifiers).point()],
                closed: false,
                style: Style::Next,
            });
        }
        shapes
    }

    fn panel(&self, view: &ToolView) -> Panel {
        let height = |t: &Option<ContentHash>| t.as_ref().map(|t| view.assets.base_size(t).y);
        let look = self.look(view.scene);
        let widgets = vec![
            Widget::Caption("New walls".into()),
            Widget::Menu {
                id: "blocks".into(),
                options: PRESETS.iter().map(|p| p.1.to_string()).collect(),
                selected: self.preset,
            },
            slot("texture", "Texture", look.style.clone(), NO_TEXTURE),
            Widget::Hint(
                view.says("Click a wall texture (category \"walls\") or drop one here; walls are drawn with it, as thick as it is high.", "Tap a wall texture in the Library (category \"walls\"); walls are drawn with it, as thick as it is high.")
                    .into(),
            ),
            Widget::Button {
                id: "use".into(),
                label: "Use picked asset".into(),
                enabled: view.picked_asset.is_some(),
            },
            Widget::Button {
                id: "none".into(),
                label: "No texture (logical only)".into(),
                enabled: look.style.is_some(),
            },
            thickness_widget(view, "thickness", look.thickness, height(&look.style)),
            Widget::Button {
                id: "texture-thickness".into(),
                label: "As thick as the texture".into(),
                enabled: look.thickness.is_some(),
            },
            shadow_menu("shadow", look.shadow),
        ];
        let mut panel = Panel::new(widgets);
        if let Some(wall) = view.selection.wall().and_then(|id| view.scene.wall(id)) {
            let index = PRESETS
                .iter()
                .position(|p| p.0 == wall.blocks)
                .unwrap_or_default();
            panel.select([
                Widget::Caption("Selected wall".into()),
                Widget::Menu {
                    id: "sel-blocks".into(),
                    options: PRESETS.iter().map(|p| p.1.to_string()).collect(),
                    selected: index,
                },
                slot("sel-texture", "Texture", wall.style.clone(), NO_TEXTURE),
                Widget::Button {
                    id: "sel-use".into(),
                    label: "Use picked asset".into(),
                    enabled: view.picked_asset.is_some(),
                },
                Widget::Button {
                    id: "sel-none".into(),
                    label: "No texture (logical only)".into(),
                    enabled: wall.style.is_some(),
                },
                thickness_widget(view, "sel-thickness", wall.thickness, height(&wall.style)),
                Widget::Button {
                    id: "sel-texture-thickness".into(),
                    label: "As thick as the texture".into(),
                    enabled: wall.thickness.is_some(),
                },
                shadow_menu("sel-shadow", wall.shadow),
            ]);
            panel.widgets.extend(sense_widgets(view, wall));
        }
        panel
    }

    fn panel_event(&mut self, cx: &mut ToolContext, event: &PanelEvent) {
        match event {
            PanelEvent::Menu { id, index } if id == "blocks" && *index < PRESETS.len() => {
                self.preset = *index;
            }
            PanelEvent::Menu { id, index } if id == "sel-blocks" => {
                let (Some(&(blocks, _)), Some(wall)) = (PRESETS.get(*index), cx.selection.wall())
                else {
                    return;
                };
                let result = walls::set_blocking(cx.editor, wall, blocks);
                cx.say(match result {
                    Ok(()) => "Wall changed".to_string(),
                    Err(e) => format!("Could not change the wall: {e}"),
                });
            }
            PanelEvent::Drop { id, asset, .. } if id == "texture" => {
                self.set_texture(cx, Some(asset.clone()));
            }
            PanelEvent::Drop { id, asset, .. } if id == "sel-texture" => {
                Self::set_selected_texture(cx, Some(asset.clone()));
            }
            PanelEvent::Button { id } if id == "use" || id == "sel-use" => {
                match cx.picked_asset.cloned() {
                    Some(asset) if id == "use" => self.set_texture(cx, Some(asset)),
                    Some(asset) => Self::set_selected_texture(cx, Some(asset)),
                    None => cx.say("Pick a wall texture in the library first"),
                }
            }
            PanelEvent::Button { id } if id == "none" => self.set_texture(cx, None),
            PanelEvent::Button { id } if id == "sel-none" => Self::set_selected_texture(cx, None),
            PanelEvent::Slider { id, value } if id == "thickness" => {
                let thickness = value.clamp(THICKNESS.0, THICKNESS_LIMIT);
                self.set_look(cx.editor.scene(), |look| look.thickness = Some(thickness));
            }
            PanelEvent::Slider { id, value } if id == "sel-thickness" => {
                self.set_selected_thickness(cx, *value);
            }
            PanelEvent::SliderDone { id } if id == "sel-thickness" => self.finish_thickness(cx),
            // Any other entry replaces a setting from the file MapSloth
            // doesn't know (ADR-0089); that one keeps it.
            PanelEvent::Menu { id, index } if id == "sel-oneway" && *index != KEPT_SETTING_SIDE => {
                Self::edit_senses(cx, |w| {
                    w.set_one_way((*index == 1).then_some(w.one_way.unwrap_or(OneWay::Left)));
                });
            }
            PanelEvent::Button { id } if id == "sel-flip" => {
                Self::edit_senses(cx, |w| w.one_way = w.one_way.map(OneWay::flipped));
            }
            PanelEvent::Menu { id, index }
                if id == "sel-proximity" && *index != KEPT_SETTING_PROXIMITY =>
            {
                let mode = match index {
                    1 => Some(ProximityMode::Near),
                    2 => Some(ProximityMode::Far),
                    _ => None,
                };
                Self::edit_senses(cx, |w| {
                    w.set_proximity(mode.map(|mode| Proximity {
                        mode,
                        distance: w.proximity.map_or(PROXIMITY_DISTANCE, |p| p.distance),
                    }));
                });
            }
            PanelEvent::Slider { id, value } if id == "sel-proximity-distance" => {
                let distance = *value;
                Self::edit_senses(cx, |w| {
                    if let Some(p) = w.proximity.as_mut() {
                        p.distance = distance;
                    }
                });
            }
            PanelEvent::Button { id } if id == "texture-thickness" => {
                self.set_look(cx.editor.scene(), |look| look.thickness = None);
            }
            PanelEvent::Menu { id, index } if id == "shadow" => {
                self.set_look(cx.editor.scene(), |look| look.shadow = *index == 1);
            }
            PanelEvent::Menu { id, index } if id == "sel-shadow" => {
                if let Some(wall) = cx.selection.wall()
                    && let Err(e) = walls::set_shadow(cx.editor, wall, *index == 1)
                {
                    cx.say(format!("Could not change the wall: {e}"));
                }
            }
            PanelEvent::Button { id } if id == "sel-texture-thickness" => {
                if let Some(wall) = cx.selection.wall()
                    && let Err(e) = walls::set_thickness(cx.editor, wall, None)
                {
                    cx.say(format!("Could not change the wall: {e}"));
                }
            }
            _ => {}
        }
    }

    fn asset_picked(&mut self, cx: &mut ToolContext, asset: &ContentHash) -> Handled {
        self.set_texture(cx, Some(asset.clone()));
        Handled::Yes
    }

    fn settings(&self) -> ToolSettings {
        let mut settings: ToolSettings = [("blocks".to_string(), self.preset.to_string())].into();
        if let Some(texture) = &self.look.style {
            settings.insert("texture".into(), texture.as_str().into());
        }
        if let Some(t) = self.look.thickness {
            settings.insert("thickness".into(), t.to_string());
        }
        settings.insert("shadow".into(), self.look.shadow.to_string());
        settings
    }

    fn restore(&mut self, settings: &ToolSettings) {
        if let Some(i) = brush::option(&PRESETS, settings, "blocks") {
            self.preset = i;
        }
        self.look.style = settings.get("texture").and_then(|t| ContentHash::parse(t));
        self.look.shadow = settings.get("shadow").is_some_and(|s| s == "true");
        self.look.thickness = settings
            .get("thickness")
            .and_then(|t| t.parse::<f64>().ok())
            .filter(|t| t.is_finite())
            .map(|t| t.clamp(THICKNESS.0, THICKNESS_LIMIT));
    }
}

#[cfg(test)]
mod tests {
    use mapsloth_domain::{command::SetWallCommand, opaque::Opaque};

    use super::*;
    use mapsloth_plugin_api::PointerKind;

    use crate::testing::Harness;

    fn stone() -> ContentHash {
        ContentHash::parse(&format!("sha256-{}", "5".repeat(64))).unwrap()
    }

    fn slide(h: &mut Harness, tool: &mut WallTool, id: &str, value: f64) {
        h.panel_event(
            tool,
            PanelEvent::Slider {
                id: id.into(),
                value,
            },
        );
        h.panel_event(tool, PanelEvent::SliderDone { id: id.into() });
    }

    #[test]
    fn a_touch_ui_says_tap_and_done_instead_of_click_and_enter() {
        let said = |touch: bool| {
            let mut h = Harness::new();
            h.touch = touch;
            let mut tool = WallTool::default();
            h.click(&mut tool, 2.0, 2.0);
            h.click(&mut tool, 6.0, 2.0);
            h.status.clone()
        };
        assert!(said(false).contains("press Enter"), "{}", said(false));
        let touch = said(true);
        assert!(touch.contains("Done") && touch.contains("tap"), "{touch}");
        assert!(
            !touch.contains("Enter") && !touch.contains("Esc"),
            "{touch}"
        );
    }

    #[test]
    fn a_finger_finishes_a_wall_near_its_last_point() {
        let finish = |kind: PointerKind| {
            let mut h = Harness::new();
            h.kind = kind;
            let mut tool = WallTool::default();
            h.click(&mut tool, 2.0, 2.0);
            h.click(&mut tool, 6.0, 2.0);
            // 16 px (half a cell at the harness's zoom) beside the last point.
            h.click(&mut tool, 6.5, 2.0);
            tool.drafting()
        };
        assert!(
            !finish(PointerKind::Touch),
            "a fingertip's reach finishes it"
        );
        assert!(finish(PointerKind::Mouse), "a mouse adds a point there");
    }

    #[test]
    fn new_walls_and_the_selected_wall_have_their_own_thickness() {
        let mut h = Harness::new();
        let mut tool = WallTool::default();
        tool.asset_picked(&mut h.cx(), &stone());
        slide(&mut h, &mut tool, "thickness", 0.3);
        for (x, y) in [(2.0, 2.0), (8.0, 2.0), (8.0, 2.0)] {
            h.click(&mut tool, x, y);
        }
        let wall = h.scene().level_walls().next().expect("a wall").clone();
        assert_eq!(wall.thickness, Some(0.3), "new walls take it");
        assert_eq!(
            h.selection.wall(),
            Some(wall.id),
            "the new wall is selected"
        );

        // The new-wall slider leaves the selected wall alone ...
        slide(&mut h, &mut tool, "thickness", 0.6);
        assert_eq!(h.scene().wall(wall.id).unwrap().thickness, Some(0.3));
        // ... its own changes it, a drag in one undo step.
        h.panel_event(
            &mut tool,
            PanelEvent::Slider {
                id: "sel-thickness".into(),
                value: 0.5,
            },
        );
        slide(&mut h, &mut tool, "sel-thickness", 0.8);
        assert_eq!(h.scene().wall(wall.id).unwrap().thickness, Some(0.8));
        assert!(h.editor.undo().unwrap());
        assert_eq!(h.scene().wall(wall.id).unwrap().thickness, Some(0.3));
        h.panel_event(
            &mut tool,
            PanelEvent::Button {
                id: "sel-texture-thickness".into(),
            },
        );
        assert_eq!(h.scene().wall(wall.id).unwrap().thickness, None);
        assert_eq!(tool.look.thickness, Some(0.6));
    }

    #[test]
    fn walls_are_drawn_with_the_texture_in_the_slot() {
        let mut h = Harness::new();
        let mut tool = WallTool::default();
        assert_eq!(tool.asset_picked(&mut h.cx(), &stone()), Handled::Yes);
        for (x, y) in [(2.0, 2.0), (8.0, 2.0), (8.0, 2.0)] {
            h.click(&mut tool, x, y);
        }
        let wall = h.scene().level_walls().next().expect("a wall").clone();
        assert_eq!(wall.style, Some(stone()));
        // A picked texture goes to new walls, not the selected one.
        tool.panel_event(&mut h.cx(), &PanelEvent::Button { id: "none".into() });
        assert_eq!(h.scene().wall(wall.id).unwrap().style, Some(stone()));
        assert_eq!(tool.look.style, None);
        // The selected wall's own buttons change it.
        tool.panel_event(
            &mut h.cx(),
            &PanelEvent::Button {
                id: "sel-none".into(),
            },
        );
        assert_eq!(h.scene().wall(wall.id).unwrap().style, None, "logical only");
        tool.asset_picked(&mut h.cx(), &stone());
        let mut again = WallTool::default();
        again.restore(&tool.settings());
        assert_eq!(again.look.style, Some(stone()), "remembered");
    }

    #[test]
    fn new_walls_look_like_the_ones_on_their_level() {
        let mut h = Harness::new();
        let mut tool = WallTool::default();
        tool.asset_picked(&mut h.cx(), &stone());
        let menu = |id: &str| PanelEvent::Menu {
            id: id.into(),
            index: 1,
        };
        h.panel_event(&mut tool, menu("shadow"));
        for (x, y) in [(2.0, 2.0), (8.0, 2.0), (8.0, 2.0)] {
            h.click(&mut tool, x, y);
        }
        let wall = h.scene().level_walls().next().unwrap().clone();
        assert!(wall.shadow);
        // Another tool, set to something else, on this level: like its walls.
        let mut other = WallTool::default();
        assert_eq!(other.look(h.scene()).style, Some(stone()));
        assert!(other.look(h.scene()).shadow);
        // What is chosen here counts from then on.
        other.panel_event(&mut h.cx(), &PanelEvent::Button { id: "none".into() });
        assert_eq!(other.look(h.scene()).style, None);
        assert!(other.look(h.scene()).shadow, "the rest stays");
    }

    #[test]
    fn a_selected_walls_shadow_is_switched() {
        let mut h = Harness::new();
        let mut tool = WallTool::default();
        for (x, y) in [(2.0, 2.0), (8.0, 2.0), (8.0, 2.0)] {
            h.click(&mut tool, x, y);
        }
        for on in [true, false] {
            let index = usize::from(on);
            let id = "sel-shadow".into();
            h.panel_event(&mut tool, PanelEvent::Menu { id, index });
            assert_eq!(h.scene().level_walls().next().unwrap().shadow, on);
        }
    }

    #[test]
    fn backspace_takes_the_last_point_back_and_keeps_the_previous_wall() {
        let mut h = Harness::new();
        let mut tool = WallTool::default();
        for (x, y) in [(2.0, 2.0), (8.0, 2.0), (8.0, 2.0)] {
            h.click(&mut tool, x, y);
        }
        h.click(&mut tool, 2.0, 6.0);
        h.click(&mut tool, 9.0, 9.0);
        assert_eq!(tool.key(&mut h.cx(), ToolKey::Delete), Handled::Yes);
        assert_eq!(tool.draft.len(), 1);
        assert_eq!(h.scene().level_walls().count(), 1, "the first wall stays");
        h.click(&mut tool, 8.0, 6.0);
        assert_eq!(tool.key(&mut h.cx(), ToolKey::Enter), Handled::Yes);
        let last = h.scene().level_walls().last().unwrap();
        assert_eq!(
            last.points,
            vec![Point::new(2.0, 6.0), Point::new(8.0, 6.0)]
        );
        // Without a draft, Delete is the host's (deleting the selection).
        assert_eq!(tool.key(&mut h.cx(), ToolKey::Delete), Handled::No);
    }

    #[test]
    fn clicking_the_last_point_again_finishes_the_wall() {
        let mut h = Harness::new();
        let mut tool = WallTool::default();
        h.click(&mut tool, 2.0, 2.0);
        h.click(&mut tool, 8.0, 2.0);
        assert_eq!(h.overlay(&tool).len(), 3);
        h.click(&mut tool, 8.0, 2.0);
        let wall = h.scene().level_walls().next().expect("a wall");
        assert_eq!(
            wall.points,
            vec![Point::new(2.0, 2.0), Point::new(8.0, 2.0)]
        );
        assert_eq!(h.selection.wall(), Some(wall.id));
    }

    #[test]
    fn clicking_the_first_point_closes_a_room() {
        let mut h = Harness::new();
        let mut tool = WallTool::default();
        for (x, y) in [(2.0, 2.0), (8.0, 2.0), (8.0, 6.0), (2.0, 2.0)] {
            h.click(&mut tool, x, y);
        }
        let wall = h.scene().level_walls().next().expect("a wall");
        assert_eq!(wall.points.first(), wall.points.last(), "a loop");
    }

    #[test]
    fn the_same_click_again_closes_a_room_wherever_it_snapped() {
        let mut h = Harness::new();
        let mut tool = WallTool::default();
        // Snapped a good way off, at (2, 2).
        for (x, y) in [(2.2, 2.2), (8.0, 2.0), (8.0, 6.0), (2.2, 2.2)] {
            h.click(&mut tool, x, y);
        }
        let wall = h.scene().level_walls().next().expect("a wall");
        assert_eq!(wall.points.len(), 4);
        assert_eq!(wall.points.first(), wall.points.last(), "a loop");
    }

    #[test]
    fn the_menus_set_new_walls_and_the_selected_one_apart() {
        let mut h = Harness::new();
        let mut tool = WallTool::default();
        let menu = |id: &str, index| PanelEvent::Menu {
            id: id.into(),
            index,
        };
        h.panel_event(&mut tool, menu("blocks", 1));
        h.click(&mut tool, 2.0, 2.0);
        h.click(&mut tool, 6.0, 2.0);
        assert_eq!(tool.key(&mut h.cx(), ToolKey::Enter), Handled::Yes);
        let id = h.selection.wall().unwrap();
        assert_eq!(h.scene().wall(id).unwrap().blocks, Blocking::TERRAIN);
        h.panel_event(&mut tool, menu("blocks", 2));
        assert_eq!(
            h.scene().wall(id).unwrap().blocks,
            Blocking::TERRAIN,
            "unchanged"
        );
        h.panel_event(&mut tool, menu("sel-blocks", 3));
        assert_eq!(h.scene().wall(id).unwrap().blocks, Blocking::ETHEREAL);
        assert_eq!(tool.preset, 2, "new walls");
    }

    /// Settings from the file MapSloth doesn't know show last and stay
    /// until another is picked; picking one leaves the other (ADR-0089).
    #[test]
    fn settings_from_the_file_show_until_another_is_picked() {
        let mut h = Harness::new();
        let id = h.wall(&[(2.0, 2.0), (6.0, 2.0)]);
        let mut wall = h.scene().wall(id).unwrap().clone();
        wall.opaque = Opaque::new("{}")
            .with_unknown(Wall::ONE_WAY, "odd")
            .with_unknown(Wall::PROXIMITY, "sometimes");
        h.editor.execute(&SetWallCommand { wall }).unwrap();
        h.selection.set_wall(Some(id));
        let mut tool = WallTool::default();
        let shown = |h: &Harness, tool: &WallTool, which: &str| {
            h.panel(tool)
                .widgets
                .into_iter()
                .find_map(|w| match w {
                    Widget::Choice {
                        id,
                        options,
                        selected,
                        ..
                    }
                    | Widget::Menu {
                        id,
                        options,
                        selected,
                    } if id == which => Some(options[selected].clone()),
                    _ => None,
                })
                .unwrap()
        };
        assert_eq!(shown(&h, &tool, "sel-oneway"), "“odd” (from the file)");
        assert_eq!(
            shown(&h, &tool, "sel-proximity"),
            "Sight and light: sometimes (from the file)"
        );
        let menu = |id: &str, index: usize| PanelEvent::Menu {
            id: id.into(),
            index,
        };
        h.panel_event(&mut tool, menu("sel-oneway", KEPT_SETTING_SIDE));
        h.panel_event(&mut tool, menu("sel-oneway", 0));
        let wall = h.scene().wall(id).unwrap().clone();
        assert_eq!(wall.opaque.unknown(Wall::ONE_WAY), None, "both sides now");
        assert_eq!(wall.opaque.unknown(Wall::PROXIMITY), Some("sometimes"));
        assert_eq!(shown(&h, &tool, "sel-oneway"), "From both sides");
    }

    #[test]
    fn a_selected_wall_becomes_one_way_and_lets_sight_pass_up_close() {
        let mut h = Harness::new();
        let id = h.wall(&[(2.0, 2.0), (6.0, 2.0)]);
        h.selection.set_wall(Some(id));
        let mut tool = WallTool::default();
        let menu = |id: &str, index: usize| PanelEvent::Menu {
            id: id.into(),
            index,
        };
        let wall = |h: &Harness| h.scene().wall(id).unwrap().clone();
        h.panel_event(&mut tool, menu("sel-oneway", 1));
        assert_eq!(wall(&h).one_way, Some(OneWay::Left));
        h.panel_event(
            &mut tool,
            PanelEvent::Button {
                id: "sel-flip".into(),
            },
        );
        assert_eq!(wall(&h).one_way, Some(OneWay::Right));
        h.panel_event(&mut tool, menu("sel-proximity", 1));
        assert_eq!(
            wall(&h).proximity,
            Some(Proximity {
                mode: ProximityMode::Near,
                distance: PROXIMITY_DISTANCE
            })
        );
        h.panel_event(
            &mut tool,
            PanelEvent::Slider {
                id: "sel-proximity-distance".into(),
                value: 3.5,
            },
        );
        h.panel_event(&mut tool, menu("sel-proximity", 2));
        assert_eq!(
            wall(&h).proximity,
            Some(Proximity {
                mode: ProximityMode::Far,
                distance: 3.5
            }),
            "the distance stays"
        );
        h.panel_event(&mut tool, menu("sel-oneway", 0));
        h.panel_event(&mut tool, menu("sel-proximity", 0));
        assert_eq!((wall(&h).one_way, wall(&h).proximity), (None, None));
    }
}
