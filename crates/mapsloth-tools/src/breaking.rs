//! The Break tool (ADR-0047): click an object, then click impact points on
//! it or a crack line across it; the panel sets how many pieces and how
//! jagged. The cracks are previewed live; Enter (or Break) replaces the
//! object with its pieces in one undo step. Pieces stay in place.
//!
//! On walls (ADR-0070): a click on a door or window breaks it; a click on a
//! wall breaks a breach into it (*Breach width*), a drag along it a breach
//! as long as the drag.

use mapsloth_application::{
    arrange,
    breaking::{self, BreakOptions, Cut},
    doors,
};
use mapsloth_domain::door::DoorState;

use crate::door::WALL_REACH;
use mapsloth_domain::{geometry::Point, id::ObjectId, scene::PlacedObject};
use mapsloth_plugin_api::{
    Click, Cursor, Handled, Panel, PanelEvent, PointerEvent, PointerPhase, Shape, Style, Tool,
    ToolContext, ToolKey, ToolSettings, ToolView, Widget,
};

/// Range of the Pieces slider.
const PIECES: (f64, f64) = (3.0, 40.0);
/// Range of the Breach width slider, in cells.
const BREACH: (f64, f64) = (0.5, 4.0);

/// How the object breaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Mode {
    /// Cracks radiate from clicked points.
    #[default]
    Impacts,
    /// It splits along a clicked line.
    Line,
}

/// Previewed pieces' outlines and the object, points and options they
/// were made from.
#[derive(Debug)]
struct Preview {
    object: PlacedObject,
    points: Vec<Point>,
    options: BreakOptions,
    pieces: Vec<Vec<Point>>,
}

/// Breaks objects.
#[derive(Debug)]
pub struct BreakTool {
    mode: Mode,
    /// The object being broken.
    target: Option<ObjectId>,
    /// Impact points or the crack line, in grid units.
    points: Vec<Point>,
    options: BreakOptions,
    click: Option<Click>,
    /// Where the pointer is (for the line's next segment).
    cursor: Option<Point>,
    preview: Option<Preview>,
    /// How wide a clicked breach is, in cells.
    breach: f64,
    /// Where the pointer was pressed (a drag along a wall breaches it).
    pressed: Option<Point>,
}

impl Default for BreakTool {
    fn default() -> Self {
        Self {
            mode: Mode::default(),
            target: None,
            points: Vec::new(),
            options: BreakOptions::default(),
            click: None,
            cursor: None,
            preview: None,
            breach: 1.0,
            pressed: None,
        }
    }
}

impl BreakTool {
    /// Breaks the door or window at `p`, else a breach into the wall there
    /// (to `to` along it, else *Breach width* wide); `false` if there is no
    /// wall there or an object is being broken.
    fn break_wall(&mut self, cx: &mut ToolContext, p: Point, to: Option<Point>) -> bool {
        if !self.points.is_empty() {
            return false;
        }
        let reach = cx.view().reach(WALL_REACH);
        if let Some(id) = doors::door_at(cx.editor.scene(), p, reach) {
            if cx
                .editor
                .scene()
                .door(id)
                .is_some_and(|d| d.state == DoorState::Broken)
            {
                cx.say("Already broken – the Door tool repairs it");
                return true;
            }
            let message = match doors::break_door(cx.editor, id) {
                Ok(()) => {
                    cx.selection.clear();
                    cx.selection.set_door(Some(id));
                    "Broken – it stays open (a window still keeps tokens out); the Door tool repairs it"
                        .to_string()
                }
                Err(e) => format!("Could not break it: {e}"),
            };
            self.target = None;
            cx.say(message);
            return true;
        }
        match doors::breach(cx.editor, cx.ids, p, to, reach, self.breach) {
            Ok(Some(id)) => {
                self.target = None;
                cx.selection.clear();
                cx.selection.set_door(Some(id));
                cx.say(
                    "Breach broken into the wall – tokens and sight pass; the Door tool repairs it",
                );
                true
            }
            Ok(None) => false,
            Err(e) => {
                cx.say(format!("Could not break the wall: {e}"));
                true
            }
        }
    }

    fn cut(&self) -> Option<Cut> {
        match self.mode {
            Mode::Impacts if !self.points.is_empty() => Some(Cut::Impacts(self.points.clone())),
            Mode::Line if self.points.len() >= 2 => Some(Cut::Line(self.points.clone())),
            _ => None,
        }
    }

    /// The target object as it is now, if it still exists.
    fn object<'a>(&self, view: &'a ToolView) -> Option<&'a PlacedObject> {
        view.scene.object(self.target?)
    }

    /// Recomputes the previewed pieces after a change.
    fn update(&mut self, view: &ToolView) {
        self.preview = None;
        let (Some(object), Some(cut)) = (self.object(view), self.cut()) else {
            return;
        };
        let base = view.assets.base_size(&object.asset);
        let pieces = breaking::piece_outlines(object, base, &cut, self.options);
        self.preview = Some(Preview {
            object: object.clone(),
            points: self.points.clone(),
            options: self.options,
            pieces,
        });
    }

    /// The preview, if it still matches the object and the points.
    fn pieces<'a>(&'a self, view: &ToolView) -> Option<&'a [Vec<Point>]> {
        let p = self.preview.as_ref()?;
        let current = self.object(view)?;
        (*current == p.object && p.points == self.points && p.options == self.options)
            .then_some(p.pieces.as_slice())
    }

    fn reset(&mut self) {
        self.points.clear();
        self.preview = None;
    }

    fn apply(&mut self, cx: &mut ToolContext) {
        let (Some(target), Some(cut)) = (self.target, self.cut()) else {
            cx.say(match self.mode {
                Mode::Impacts => cx.view().says(
                    "Click an object, then where it is struck",
                    "Tap an object, then where it is struck",
                ),
                Mode::Line => cx.view().says(
                    "Click an object, then at least two points of the crack",
                    "Tap an object, then at least two points of the crack",
                ),
            });
            return;
        };
        let message = match breaking::break_object(
            cx.editor,
            cx.ids,
            cx.assets,
            target,
            &cut,
            self.options,
        ) {
            Ok(pieces) if pieces.is_empty() => {
                "That doesn't split it – put the points on the object".to_string()
            }
            Ok(pieces) => {
                let n = pieces.len();
                cx.selection.set(pieces);
                self.target = None;
                self.reset();
                format!("Broken into {n} pieces – drag them apart with the Select tool")
            }
            Err(e) => format!("Could not break it: {e}"),
        };
        cx.say(message);
    }

    fn clicked(&mut self, cx: &mut ToolContext, event: &PointerEvent) {
        let p = event.world;
        if self.break_wall(cx, p, None) {
            self.update(&cx.view());
            return;
        }
        let hit = arrange::objects_at(cx.editor.scene(), cx.assets, p)
            .first()
            .copied();
        let on_target = self.target.is_some_and(|t| {
            cx.editor
                .scene()
                .object(t)
                .is_some_and(|o| o.covers(cx.assets.base_size(&o.asset), p))
        });
        match (self.target, hit) {
            // Another object: break that one instead.
            (_, Some(id)) if !on_target && (self.points.is_empty() || self.target.is_none()) => {
                self.target = Some(id);
                self.reset();
                cx.selection.set([id]);
                cx.say(match self.mode {
                    Mode::Impacts => cx.view().says(
                        "Click where it is struck (several points: several impacts)",
                        "Tap where it is struck (several points: several impacts)",
                    ),
                    Mode::Line => cx.view().says(
                        "Click the crack's points across it; Enter breaks it",
                        "Tap the crack's points across it; Done breaks it",
                    ),
                });
            }
            (None, None) => cx.say(
                cx.view()
                    .says("Click the object to break", "Tap the object to break"),
            ),
            _ => {
                self.points.push(p);
                if self.mode == Mode::Impacts {
                    cx.say(cx.view().says(
                        "Enter breaks it; another click adds an impact; Backspace takes one back",
                        "Done breaks it; another tap adds an impact; Undo point takes one back",
                    ));
                }
            }
        }
        self.update(&cx.view());
    }
}

impl Tool for BreakTool {
    fn drafting(&self) -> bool {
        !self.points.is_empty()
    }

    fn id(&self) -> &str {
        "mapsloth.break"
    }

    fn name(&self) -> &str {
        "Break"
    }

    fn shortcut(&self) -> Option<char> {
        Some('6')
    }

    fn group(&self) -> &str {
        "objects"
    }

    fn icon(&self) -> &str {
        "M4 4l7 7-3 3 5 7M14 4l-2 6 5 2-1 8"
    }

    fn hint(&self) -> &str {
        "Click an object, then where it is struck (or a crack line across it); Enter breaks it, Backspace takes a point back, Esc starts over. Click a door or window to break it, a wall to break a breach into it (or drag along the wall); those break their own way, without the object settings."
    }
    fn touch_hint(&self) -> &str {
        "Tap an object, then where it is struck (or a crack line across it); Done breaks it, Undo point takes a point back, Cancel starts over. Tap a door or window to break it, a wall to break a breach into it (or drag along the wall); those break their own way, without the object settings."
    }

    fn cursor(&self) -> Cursor {
        Cursor::Crosshair
    }

    fn keeps_objects(&self) -> bool {
        true
    }

    fn activate(&mut self, cx: &mut ToolContext) {
        // A single selected object is the one to break.
        if let [id] = cx.selection.ids() {
            self.target = Some(*id);
        }
        self.reset();
    }

    fn deactivate(&mut self, _cx: &mut ToolContext) {
        self.target = None;
        self.reset();
        self.click = None;
    }

    fn key(&mut self, cx: &mut ToolContext, key: ToolKey) -> Handled {
        match key {
            ToolKey::Enter if self.target.is_some() => {
                self.apply(cx);
                Handled::Yes
            }
            ToolKey::Escape if !self.points.is_empty() => {
                self.reset();
                cx.say("Points cleared");
                Handled::Yes
            }
            ToolKey::Escape if self.target.is_some() => {
                self.target = None;
                cx.selection.clear();
                cx.say(
                    cx.view()
                        .says("Click the object to break", "Tap the object to break"),
                );
                Handled::Yes
            }
            ToolKey::Delete if !self.points.is_empty() => {
                self.points.pop();
                self.update(&cx.view());
                Handled::Yes
            }
            _ => Handled::No,
        }
    }

    fn pointer(&mut self, cx: &mut ToolContext, event: &PointerEvent) {
        self.cursor = Some(event.world);
        match event.phase {
            PointerPhase::Press => {
                self.click = Some(Click::press(event.screen));
                self.pressed = Some(event.world);
            }
            PointerPhase::Drag => {
                if let Some(click) = &mut self.click {
                    click.moved(event.screen);
                }
            }
            PointerPhase::Release => match (self.click.take(), self.pressed.take()) {
                (Some(c), _) if !c.dragged() => self.clicked(cx, event),
                // A drag along a wall: a breach that long.
                (Some(_), Some(from)) if self.break_wall(cx, from, Some(event.world)) => {
                    self.update(&cx.view());
                }
                _ => {}
            },
            PointerPhase::Hover => {}
        }
    }

    fn overlay(&self, view: &ToolView) -> Vec<Shape> {
        let mut shapes = Vec::new();
        let Some(object) = self.object(view) else {
            return shapes;
        };
        let base = view.assets.base_size(&object.asset);
        shapes.push(Shape::Line {
            points: object.outline(base),
            closed: true,
            style: Style::Highlight,
        });
        if let Some(pieces) = self.pieces(view) {
            for piece in pieces {
                shapes.push(Shape::Line {
                    points: piece.clone(),
                    closed: true,
                    style: Style::Draft,
                });
            }
        }
        if self.mode == Mode::Line && !self.points.is_empty() {
            shapes.push(Shape::Line {
                points: self.points.clone(),
                closed: false,
                style: Style::Next,
            });
            if let (Some(&last), Some(cursor)) = (self.points.last(), self.cursor) {
                shapes.push(Shape::Line {
                    points: vec![last, cursor],
                    closed: false,
                    style: Style::Next,
                });
            }
        }
        if !self.points.is_empty() {
            shapes.push(Shape::Dots {
                points: self.points.clone(),
                style: Style::Draft,
            });
        }
        shapes
    }

    fn panel(&self, view: &ToolView) -> Panel {
        let pieces = self.pieces(view).map_or(0, <[_]>::len);
        let state = match (self.object(view), pieces) {
            (None, _) => view
                .says("Click the object to break.", "Tap the object to break.")
                .to_string(),
            (Some(_), 0) if self.points.is_empty() => match self.mode {
                Mode::Impacts => view
                    .says("Click where it is struck.", "Tap where it is struck.")
                    .to_string(),
                Mode::Line => view
                    .says(
                        "Click the crack's points across it.",
                        "Tap the crack's points across it.",
                    )
                    .to_string(),
            },
            (Some(_), 0) => "That doesn't split it yet.".to_string(),
            (Some(_), n) => format!("Breaks into {n} pieces ({}).", view.says("Enter", "Done")),
        };
        Panel::new(vec![
                Widget::Caption("Objects".into()),
                Widget::Menu {
                    id: "mode".into(),
                    options: vec!["Impact points".into(), "Crack line".into()],
                    selected: usize::from(self.mode == Mode::Line),
                },
                Widget::Slider {
                    id: "pieces".into(),
                    label: format!("Pieces: about {}", self.options.pieces),
                    min: PIECES.0,
                    max: PIECES.1,
                    value: f64::from(self.options.pieces),
                },
                Widget::Slider {
                    id: "roughness".into(),
                    label: format!("Roughness: {:.0} %", self.options.roughness * 100.0),
                    min: 0.0,
                    max: 1.0,
                    value: self.options.roughness,
                },
                Widget::Button {
                    id: "reseed".into(),
                    label: "New pattern".into(),
                    enabled: true,
                },
                Widget::Hint(state),
                Widget::Button {
                    id: "break".into(),
                    label: "Break".into(),
                    enabled: pieces > 0,
                },
                Widget::Hint(
                    view.says("Backspace takes the last point back; Esc starts over. Pieces stay in place: move them with the Select tool.", "Undo point takes the last point back; Cancel starts over. Pieces stay in place: move them with the Select tool.")
                        .into(),
                ),
                Widget::Caption("Walls, doors and windows".into()),
                Widget::Slider {
                    id: "breach".into(),
                    label: format!("Breach width: {:.1} cells", self.breach),
                    min: BREACH.0,
                    max: BREACH.1,
                    value: self.breach,
                },
                Widget::Hint(
                    view.says("Click a door or window to break it, a wall to break a breach into it, or drag along a wall for a breach that long. They break their own way: the settings for objects above don't change them. The Door tool repairs them.", "Tap a door or window to break it, a wall to break a breach into it, or drag along a wall for a breach that long. They break their own way: the settings for objects above don't change them. The Door tool repairs them.")
                        .into(),
                ),
        ])
    }

    fn panel_event(&mut self, cx: &mut ToolContext, event: &PanelEvent) {
        match event {
            PanelEvent::Menu { id, index } if id == "mode" => {
                let mode = if *index == 1 {
                    Mode::Line
                } else {
                    Mode::Impacts
                };
                if mode != self.mode {
                    self.mode = mode;
                    self.points.clear();
                }
            }
            PanelEvent::Slider { id, value } if id == "pieces" => {
                self.options.pieces = value.round().clamp(PIECES.0, PIECES.1) as u32;
            }
            PanelEvent::Slider { id, value } if id == "roughness" => {
                self.options.roughness = value.clamp(0.0, 1.0);
            }
            PanelEvent::Slider { id, value } if id == "breach" => {
                self.breach = (value * 10.0).round() / 10.0;
                self.breach = self.breach.clamp(BREACH.0, BREACH.1);
                return;
            }
            PanelEvent::Button { id } if id == "reseed" => {
                self.options.seed = self
                    .options
                    .seed
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
            }
            PanelEvent::Button { id } if id == "break" => self.apply(cx),
            _ => return,
        }
        self.update(&cx.view());
    }

    fn settings(&self) -> ToolSettings {
        let mut s = ToolSettings::new();
        s.insert(
            "mode".into(),
            usize::from(self.mode == Mode::Line).to_string(),
        );
        s.insert("pieces".into(), self.options.pieces.to_string());
        s.insert("roughness".into(), self.options.roughness.to_string());
        s.insert("breach".into(), self.breach.to_string());
        s
    }

    fn restore(&mut self, settings: &ToolSettings) {
        if settings.get("mode").map(String::as_str) == Some("1") {
            self.mode = Mode::Line;
        }
        if let Some(n) = settings.get("pieces").and_then(|v| v.parse::<u32>().ok()) {
            self.options.pieces = n.clamp(PIECES.0 as u32, PIECES.1 as u32);
        }
        if let Some(r) = settings
            .get("roughness")
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite())
        {
            self.options.roughness = r.clamp(0.0, 1.0);
        }
        if let Some(b) = settings
            .get("breach")
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite())
        {
            self.breach = b.clamp(BREACH.0, BREACH.1);
        }
    }
}

#[cfg(test)]
mod tests {
    use mapsloth_application::document::place_object;
    use mapsloth_domain::door::DoorKind;
    use mapsloth_domain::{
        color::Appearance, geometry::Transform, id::LayerId, scene::ContentHash,
    };

    use super::*;
    use crate::testing::Harness;

    fn altar(h: &mut Harness) -> ObjectId {
        let asset = ContentHash::parse(&format!("sha256-{}", "a".repeat(64))).unwrap();
        let mut t = Transform::at(Point::new(5.0, 5.0));
        t.scale = Point::new(4.0, 2.0);
        place_object(
            &mut h.editor,
            &mut h.ids,
            LayerId(1),
            asset,
            t,
            Appearance::default(),
        )
        .unwrap()
    }

    #[test]
    fn clicks_and_drags_on_walls_break_doors_and_breach_walls() {
        let mut h = Harness::new();
        h.wall(&[(0.0, 10.0), (12.0, 10.0)]);
        let door = doors::place_door(
            &mut h.editor,
            &mut h.ids,
            Point::new(2.0, 10.0),
            0.3,
            1.0,
            DoorKind::Door,
            doors::DoorLook::default(),
        )
        .unwrap()
        .unwrap();
        let mut tool = BreakTool::default();
        h.click(&mut tool, 2.0, 10.0);
        assert_eq!(h.scene().door(door).unwrap().state, DoorState::Broken);
        assert_eq!(h.selection.door(), Some(door));
        // A click on the wall: a breach as wide as set.
        tool.breach = 2.0;
        h.click(&mut tool, 6.0, 10.05);
        let breach = h.selection.door().unwrap();
        let d = h.scene().door(breach).unwrap();
        assert_eq!((d.state, d.art.clone()), (DoorState::Broken, None));
        assert_eq!(d.span, (5.0 / 12.0, 7.0 / 12.0));
        // A drag along it: as long as the drag.
        h.drag_from(&mut tool, (8.0, 10.0), (11.0, 10.0));
        let long = h.selection.door().unwrap();
        assert_eq!(
            h.scene().door(long).unwrap().span,
            (8.0 / 12.0, 11.0 / 12.0)
        );
        // Off the wall nothing happens; each break is one step.
        h.click(&mut tool, 6.0, 5.0);
        assert_eq!(h.scene().doors.len(), 3);
        assert!(h.editor.undo().unwrap());
        assert_eq!(h.scene().doors.len(), 2);
        let mut kept = BreakTool::default();
        kept.restore(&tool.settings());
        assert_eq!(kept.breach, 2.0);
    }

    #[test]
    fn click_target_strike_and_enter_breaks_it_in_one_step() {
        let mut h = Harness::new();
        let target = altar(&mut h);
        let before = h.scene().clone();
        let mut tool = BreakTool::default();
        h.click(&mut tool, 5.0, 5.0);
        assert_eq!(h.selection.ids(), [target], "the first click picks it");
        h.click(&mut tool, 4.0, 4.6);
        let overlay = h.overlay(&tool);
        let outlines = overlay
            .iter()
            .filter(|s| {
                matches!(
                    s,
                    Shape::Line {
                        style: Style::Draft,
                        ..
                    }
                )
            })
            .count();
        assert!(outlines >= 3, "the pieces are previewed: {outlines}");
        tool.key(&mut h.cx(), ToolKey::Enter);
        let scene = h.scene();
        assert!(scene.object(target).is_none());
        assert!(scene.objects.len() >= 3);
        assert!(scene.objects.iter().all(|o| o.clip.is_some()));
        assert_eq!(
            h.selection.ids().len(),
            scene.objects.len(),
            "pieces selected"
        );
        h.editor.undo().unwrap();
        assert_eq!(h.scene(), &before, "one undo step");
    }

    #[test]
    fn a_crack_line_needs_two_points_and_esc_starts_over() {
        let mut h = Harness::new();
        altar(&mut h);
        let mut tool = BreakTool::default();
        h.panel_event(
            &mut tool,
            PanelEvent::Menu {
                id: "mode".into(),
                index: 1,
            },
        );
        h.click(&mut tool, 5.0, 5.0);
        h.click(&mut tool, 4.0, 3.5);
        tool.key(&mut h.cx(), ToolKey::Enter);
        assert_eq!(h.scene().objects.len(), 1, "one point is no line");
        tool.key(&mut h.cx(), ToolKey::Escape);
        assert!(tool.points.is_empty());
        h.click(&mut tool, 3.5, 3.5);
        h.click(&mut tool, 6.5, 6.5);
        tool.key(&mut h.cx(), ToolKey::Enter);
        assert!(h.scene().objects.len() >= 2, "split along the line");
    }
}
