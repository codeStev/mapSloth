//! The Break tool (ADR-0047): click an object, then click impact points on
//! it or a crack line across it; the panel sets how many pieces and how
//! jagged. The cracks are previewed live; Enter (or Break) replaces the
//! object with its pieces in one undo step. Pieces stay in place.

use mapsloth_application::{
    arrange,
    breaking::{self, BreakOptions, Cut},
};
use mapsloth_domain::{geometry::Point, id::ObjectId, scene::PlacedObject};
use mapsloth_plugin_api::{
    Button, Click, Cursor, Handled, Panel, PanelEvent, PointerEvent, PointerPhase, Shape, Style,
    Tool, ToolContext, ToolKey, ToolSettings, ToolView, Widget,
};

/// Range of the Pieces slider.
const PIECES: (f64, f64) = (3.0, 40.0);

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
#[derive(Debug, Default)]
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
}

impl BreakTool {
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
                Mode::Impacts => "Click an object, then where it is struck",
                Mode::Line => "Click an object, then at least two points of the crack",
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
        if event.button == Button::Right {
            self.points.pop();
            self.update(&cx.view());
            return;
        }
        let p = event.world;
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
                    Mode::Impacts => "Click where it is struck (several points: several impacts)",
                    Mode::Line => "Click the crack's points across it; Enter breaks it",
                });
            }
            (None, None) => cx.say("Click the object to break"),
            _ => {
                self.points.push(p);
                if self.mode == Mode::Impacts {
                    cx.say(
                        "Enter breaks it; another click adds an impact; right-click takes one back",
                    );
                }
            }
        }
        self.update(&cx.view());
    }
}

impl Tool for BreakTool {
    fn id(&self) -> &str {
        "mapsloth.break"
    }

    fn name(&self) -> &str {
        "Break"
    }

    fn shortcut(&self) -> Option<char> {
        Some('B')
    }

    fn hint(&self) -> &str {
        "Click an object, then where it is struck (or a crack line across it); Enter breaks it, Esc starts over."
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
                cx.say("Click the object to break");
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
            PointerPhase::Press => self.click = Some(Click::press(event.screen)),
            PointerPhase::Drag => {
                if let Some(click) = &mut self.click {
                    click.moved(event.screen);
                }
            }
            PointerPhase::Release => {
                if self.click.take().is_some_and(|c| !c.dragged()) {
                    self.clicked(cx, event);
                }
            }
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
            (None, _) => "Click the object to break.".to_string(),
            (Some(_), 0) if self.points.is_empty() => match self.mode {
                Mode::Impacts => "Click where it is struck.".to_string(),
                Mode::Line => "Click the crack's points across it.".to_string(),
            },
            (Some(_), 0) => "That doesn't split it yet.".to_string(),
            (Some(_), n) => format!("Breaks into {n} pieces (Enter)."),
        };
        Panel {
            widgets: vec![
                Widget::Caption("Break".into()),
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
                    "Right-click or Delete takes the last point back; Esc starts over. Pieces stay in place: move them with the Select tool."
                        .into(),
                ),
            ],
        }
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
    }
}

#[cfg(test)]
mod tests {
    use mapsloth_application::document::place_object;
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
