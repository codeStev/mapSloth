//! The Light tool: click to place a light, drag lights to move them. The
//! panel sets the radii, beam and colour of new lights, edits the selected
//! light's radii and beam, switches it on or off, and scales every light on
//! the level. Shift/Alt + wheel turn a beam (ADR-0067).

use mapsloth_application::{lights, limits, selection::Element};
use mapsloth_domain::{
    color::Color,
    geometry::Point,
    id::LightId,
    light::{FULL_CIRCLE, Light, LightAnimation, LightAnimationKind},
};
use mapsloth_plugin_api::{
    Click, Cursor, Handled, Modifiers, Panel, PanelEvent, PointerEvent, PointerPhase, Tool,
    ToolContext, ToolKey, ToolSettings, ToolView, Widget,
};

use crate::{half_cell_point, unit};

/// How close (logical pixels) a press must be to a light to grab it.
pub const LIGHT_REACH: f64 = 10.0;

/// Slider ranges of the radii in grid cells; typed values may go to the limit.
const BRIGHT: (f64, f64) = (0.0, 20.0);
const DIM: (f64, f64) = (0.5, 40.0);
const RADIUS_LIMIT: f64 = limits::MAX_LIGHT_RADIUS;

/// What the pointer is doing between press and release.
#[derive(Debug)]
enum Gesture {
    /// A press on empty space: places a light on release unless dragged.
    Place(Click),
    /// A press on a light: selects it; moves it once dragged (inside a
    /// "move light" transaction).
    Grab { id: LightId, click: Click },
}

/// Places, moves and edits lights.
#[derive(Debug)]
pub struct LightTool {
    gesture: Option<Gesture>,
    /// The level's lights when the scale-all slider started moving (the
    /// whole drag is one undo step).
    scale_base: Option<Vec<Light>>,
    /// Position of the scale-all slider (2^value is the factor).
    scale: f64,
    /// Bright and dim radius of new lights, in grid cells.
    bright: f64,
    dim: f64,
    /// Colour of new lights (`None`: a torch's).
    color: Option<Color>,
    /// Beam width (degrees, 360 = all around) and direction of new lights.
    angle: f64,
    rotation: f64,
    /// A radius or beam field is changing the selected light (an open transaction).
    editing: bool,
    /// How new lights move (ADR-0082); `None`: steady.
    animation: Option<LightAnimation>,
}

impl Default for LightTool {
    fn default() -> Self {
        let torch = Light::torch(LightId(0), Default::default());
        Self {
            gesture: None,
            scale_base: None,
            scale: 0.0,
            bright: torch.bright,
            dim: torch.dim,
            color: None,
            angle: torch.angle,
            rotation: torch.rotation,
            editing: false,
            animation: None,
        }
    }
}

/// A radius widget in the grid's unit, with cells.
fn radius(view: &ToolView, id: &str, label: &str, cells: f64, range: (f64, f64)) -> Widget {
    Widget::Number {
        id: id.into(),
        label: label.into(),
        min: range.0,
        max: range.1,
        limit: RADIUS_LIMIT,
        value: cells,
        scale: view.scene.grid.cell_size,
        unit: format!("{} · {cells:.1} cells", unit(view.scene)),
    }
}

/// Degrees Shift + wheel turns a beam by.
const TURN_STEP: f64 = 45.0;

/// A beam widget in degrees: `angle` (width) or `rotation` (direction).
fn degrees(id: &str, label: &str, value: f64, unit: &str) -> Widget {
    Widget::Number {
        id: id.into(),
        label: label.into(),
        min: 0.0,
        max: 360.0,
        limit: 360.0,
        value,
        scale: 1.0,
        unit: unit.into(),
    }
}

/// The animation menu (`prefix`: `` for new lights, `sel-` for the
/// selected one), with an animation from the file MapSloth doesn't know
/// last (`kept`, ADR-0089), and, for an animated light, its speed and
/// intensity.
fn animation_widgets(
    prefix: &str,
    animation: Option<LightAnimation>,
    kept: Option<&str>,
) -> Vec<Widget> {
    let mut out = vec![Widget::Menu {
        id: format!("{prefix}anim"),
        options: std::iter::once("Steady (no animation)".to_string())
            .chain(
                LightAnimationKind::ALL
                    .iter()
                    .map(|k| format!("Animation: {}", k.label())),
            )
            .chain(kept.map(|k| format!("Animation: {k} (from the file)")))
            .collect(),
        selected: animation
            .and_then(|a| LightAnimationKind::ALL.iter().position(|k| *k == a.kind))
            .map(|i| i + 1)
            .unwrap_or(if kept.is_some() { KEPT_ANIMATION } else { 0 }),
    }];
    if let Some(a) = animation {
        out.push(Widget::Row(vec![
            Widget::Slider {
                id: format!("{prefix}anim-speed"),
                label: format!("Speed: {}", a.speed),
                min: 0.0,
                max: 10.0,
                value: f64::from(a.speed),
            },
            Widget::Slider {
                id: format!("{prefix}anim-intensity"),
                label: format!("Intensity: {}", a.intensity),
                min: 1.0,
                max: 10.0,
                value: f64::from(a.intensity),
            },
        ]));
    }
    out
}

/// The animation menu's entry for an animation from the file MapSloth
/// doesn't know.
const KEPT_ANIMATION: usize = LightAnimationKind::ALL.len() + 1;

/// `animation` after menu entry `index` (0: steady; a new kind keeps the
/// speed and intensity).
fn animation_at(animation: Option<LightAnimation>, index: usize) -> Option<LightAnimation> {
    let kind = *LightAnimationKind::ALL.get(index.checked_sub(1)?)?;
    Some(match animation {
        Some(a) => LightAnimation { kind, ..a },
        None => LightAnimation::new(kind),
    })
}

/// `animation` with its speed (or intensity) at slider `value`.
fn animation_with(
    animation: Option<LightAnimation>,
    speed: bool,
    value: f64,
) -> Option<LightAnimation> {
    let mut a = animation?;
    let v = value.round().clamp(0.0, 10.0) as u8;
    if speed {
        a.speed = v;
    } else {
        a.intensity = v;
    }
    Some(a.clamped())
}

/// The beam widgets for a light with `angle` and `rotation`: its width and
/// where it points. Both always show, so the panel doesn't change under a
/// dragged slider.
fn beam_widgets(prefix: &str, angle: f64, rotation: f64, touch: bool) -> Vec<Widget> {
    vec![
        degrees(
            &format!("{prefix}angle"),
            "Beam",
            angle,
            if angle < FULL_CIRCLE {
                "° wide"
            } else {
                "° – all around"
            },
        ),
        degrees(
            &format!("{prefix}rotation"),
            "Direction",
            rotation,
            if touch {
                "° clockwise from down"
            } else {
                "° clockwise from down (Shift/Alt + wheel)"
            },
        ),
    ]
}

impl LightTool {
    /// Turns the selected light's beam, else the new lights' one.
    fn turn(&mut self, cx: &mut ToolContext, degrees: f64) {
        if let Some(id) = cx.selection.light() {
            let message = match lights::turn_light(cx.editor, id, degrees) {
                Ok(()) => match cx.scene().light(id) {
                    Some(l) if l.directional() => format!("Light direction {:.0}°", l.rotation),
                    _ => "The light shines all around – narrow its beam to aim it".into(),
                },
                Err(e) => format!("Could not turn the light: {e}"),
            };
            cx.say(message);
            return;
        }
        let turned = (self.rotation + degrees).rem_euclid(360.0);
        self.rotation = if (turned - turned.round()).abs() < 1e-6 {
            turned.round() % 360.0
        } else {
            turned
        };
        cx.say(if self.angle < FULL_CIRCLE {
            format!("New lights: direction {:.0}°", self.rotation)
        } else {
            "New lights shine all around – narrow their beam to aim them".into()
        });
    }

    /// Sets the selected light's beam width or direction (one undo step).
    fn set_beam(&mut self, cx: &mut ToolContext, angle: bool, value: f64) {
        let Some(id) = cx.selection.light() else {
            return;
        };
        let result = lights::edit_light(cx.editor, id, |l| {
            if angle {
                l.angle = value;
            } else {
                l.rotation = value;
            }
        });
        if let Err(e) = result {
            cx.say(format!("Could not change the light: {e}"));
        }
    }

    /// Sets the selected light's bright or dim radius to `cells` (one undo
    /// step per drag).
    fn set_radius(&mut self, cx: &mut ToolContext, bright: bool, cells: f64) {
        let Some(id) = cx.selection.light() else {
            return;
        };
        if !self.editing {
            cx.editor.begin_transaction("change light radii");
            self.editing = true;
        }
        let cells = cells.clamp(0.0, RADIUS_LIMIT);
        let result = lights::edit_light(cx.editor, id, |l| {
            if bright {
                l.bright = cells;
                l.dim = l.dim.max(cells);
            } else {
                l.dim = cells;
                l.bright = l.bright.min(cells);
            }
        });
        if let Err(e) = result {
            cx.say(format!("Could not change the light: {e}"));
        }
    }

    fn finish_editing(&mut self, cx: &mut ToolContext) {
        if std::mem::take(&mut self.editing) {
            cx.editor.commit_transaction();
            cx.say("Light changed");
        }
    }

    /// Places a light with the settings for new lights (one undo step).
    fn place(&self, cx: &mut ToolContext, at: Point) {
        cx.editor.begin_transaction("place light");
        let (bright, dim, angle, rotation) = (self.bright, self.dim, self.angle, self.rotation);
        let animation = self.animation;
        let placed = lights::place_light(cx.editor, cx.ids, at, self.color).and_then(|id| {
            lights::edit_light(cx.editor, id, |l| {
                l.dim = dim;
                l.bright = bright.min(dim);
                l.angle = angle;
                l.rotation = rotation;
                l.animation = animation;
            })
            .map(|()| id)
        });
        let message = match placed {
            Ok(id) => {
                cx.editor.commit_transaction();
                cx.selection.clear();
                cx.selection.set_light(Some(id));
                cx.view()
                    .says(
                        "Light added – change it under Selected light, O switches it",
                        "Light added – change it under Selected light, its panel switches it",
                    )
                    .to_string()
            }
            Err(e) => {
                let _ = cx.editor.rollback_transaction();
                format!("Could not add the light: {e}")
            }
        };
        cx.say(message);
    }

    fn scale_all(&mut self, cx: &mut ToolContext, value: f64) {
        if self.scale_base.is_none() {
            cx.editor.begin_transaction("scale lights");
            self.scale_base = Some(cx.scene().level_lights().cloned().collect());
        }
        self.scale = value;
        let factor = 2f64.powf(value);
        let base = self.scale_base.clone().unwrap_or_default();
        let message = match lights::scale_lights_from(cx.editor, &base, factor) {
            Ok(0) => "There are no lights on this level".to_string(),
            Ok(n) => format!("Scaling {n} lights ×{factor:.2}"),
            Err(e) => format!("Could not scale the lights: {e}"),
        };
        cx.say(message);
    }

    fn finish_scaling(&mut self, cx: &mut ToolContext) {
        if self.scale_base.take().is_some() {
            cx.editor.commit_transaction();
        }
        self.scale = 0.0;
    }
}

impl Tool for LightTool {
    fn id(&self) -> &str {
        "mapsloth.light"
    }

    fn name(&self) -> &str {
        "Light"
    }

    fn shortcut(&self) -> Option<char> {
        Some('l')
    }

    fn group(&self) -> &str {
        "notes"
    }

    fn icon(&self) -> &str {
        "M12 3a6 6 0 0 0-4 10.5V17h8v-3.5A6 6 0 0 0 12 3zM9 21h6"
    }

    fn hint(&self) -> &str {
        "Click to place a light, drag lights to move them (snapped to half cells, Ctrl: snapping on/off). Click a light to select it: [ and ] resize it, O switches it on or off, the palette recolours it, Shift/Alt + wheel turn its beam."
    }
    fn touch_hint(&self) -> &str {
        "Tap to place a light, drag lights to move them (snapped to half cells, the Snap switch turns snapping on or off). Tap a light to select it: its panel resizes it and switches it on or off, the palette recolours it."
    }

    fn cursor(&self) -> Cursor {
        Cursor::Crosshair
    }

    fn inspects(&self, element: Element) -> bool {
        matches!(element, Element::Light(_))
    }

    fn deactivate(&mut self, cx: &mut ToolContext) {
        if let Some(Gesture::Grab { click, .. }) = self.gesture.take()
            && click.dragged()
        {
            cx.editor.commit_transaction();
        }
        self.finish_scaling(cx);
        self.finish_editing(cx);
    }

    fn wheel(&mut self, cx: &mut ToolContext, delta: f64, modifiers: Modifiers) -> Handled {
        if modifiers.shift {
            self.turn(cx, if delta > 0.0 { TURN_STEP } else { -TURN_STEP });
            Handled::Yes
        } else if modifiers.alt {
            self.turn(cx, delta / 24.0);
            Handled::Yes
        } else {
            Handled::No
        }
    }

    fn key(&mut self, cx: &mut ToolContext, key: ToolKey) -> Handled {
        let dragging =
            matches!(&self.gesture, Some(Gesture::Grab { click, .. }) if click.dragged());
        if key != ToolKey::Escape || !(dragging || self.scale_base.is_some()) {
            return Handled::No;
        }
        self.gesture = None;
        self.scale_base = None;
        self.scale = 0.0;
        let message = match cx.editor.rollback_transaction() {
            Ok(()) => "Cancelled".to_string(),
            Err(e) => format!("Could not cancel: {e}"),
        };
        cx.say(message);
        Handled::Yes
    }

    fn pointer(&mut self, cx: &mut ToolContext, event: &PointerEvent) {
        match event.phase {
            PointerPhase::Press => {
                let reach = cx.view().reach(LIGHT_REACH);
                let click = Click::press(event.screen);
                self.gesture = Some(match lights::light_at(cx.scene(), event.world, reach) {
                    Some(id) => {
                        cx.selection.clear();
                        cx.selection.set_light(Some(id));
                        cx.say(cx.view().says(
            "Light selected – drag it, [ ] resize, O switches, Delete removes",
            "Light selected – drag it; its panel resizes and switches it, Delete removes it",
        ));
                        Gesture::Grab { id, click }
                    }
                    None => Gesture::Place(click),
                });
            }
            PointerPhase::Drag => match &mut self.gesture {
                Some(Gesture::Place(click)) => {
                    click.moved(event.screen);
                }
                Some(Gesture::Grab { id, click }) => {
                    let was_dragged = click.dragged();
                    if !click.moved(event.screen) {
                        return;
                    }
                    if !was_dragged {
                        cx.editor.begin_transaction("move light");
                    }
                    let (id, to) = (
                        *id,
                        half_cell_point(&cx.view(), event.world, event.modifiers),
                    );
                    if cx.scene().light(id).is_some_and(|l| l.position != to)
                        && let Err(e) = lights::edit_light(cx.editor, id, |l| l.position = to)
                    {
                        cx.say(format!("Could not move the light: {e}"));
                    }
                }
                None => {}
            },
            PointerPhase::Release => match self.gesture.take() {
                Some(Gesture::Place(click)) if !click.dragged() => {
                    let at = half_cell_point(&cx.view(), event.world, event.modifiers);
                    self.place(cx, at);
                }
                Some(Gesture::Grab { click, .. }) if click.dragged() => {
                    cx.editor.commit_transaction();
                    cx.say("Light moved");
                }
                _ => {}
            },
            PointerPhase::Hover => {}
        }
    }

    fn panel(&self, view: &ToolView) -> Panel {
        let scene = view.scene;
        let widgets = vec![
            Widget::Caption("New lights".into()),
            radius(view, "bright", "Bright", self.bright, BRIGHT),
            radius(view, "dim", "Dim", self.dim, DIM),
        ];
        let mut widgets = widgets;
        widgets.extend(beam_widgets("", self.angle, self.rotation, view.touch));
        widgets.extend(animation_widgets("", self.animation, None));
        widgets.push(Widget::Hint(match self.color {
            Some(c) => format!(
                "Colour {} – pick another in the palette with no light selected.",
                c.to_hex()
            ),
            None => "Torch colour – pick another in the palette with no light selected.".into(),
        }));
        let mut panel = Panel::new(widgets);
        if let Some(light) = view.selection.light().and_then(|id| scene.light(id)) {
            let mut selected = vec![
                Widget::Caption("Selected light".into()),
                radius(view, "sel-bright", "Bright", light.bright, BRIGHT),
                radius(view, "sel-dim", "Dim", light.dim, DIM),
            ];
            selected.extend(beam_widgets(
                "sel-",
                light.angle,
                light.rotation,
                view.touch,
            ));
            selected.extend(animation_widgets(
                "sel-",
                light.animation,
                light.opaque.unknown(Light::ANIMATION),
            ));
            selected.extend([
                Widget::Button {
                    id: "toggle".into(),
                    label: match (light.on, view.touch) {
                        (true, false) => "Switch it off (O)",
                        (true, true) => "Switch it off",
                        (false, false) => "Switch it on (O)",
                        (false, true) => "Switch it on",
                    }
                    .into(),
                    enabled: true,
                },
                Widget::Hint(format!(
                    "Colour {} – the palette recolours it.",
                    light.color.to_hex()
                )),
            ]);
            panel.select(selected);
        }
        panel.widgets.push(Widget::Slider {
            id: "scale".into(),
            label: format!(
                "Scale all lights on this level: ×{}",
                (2f64.powf(self.scale) * 100.0).round() / 100.0
            ),
            min: -2.0,
            max: 2.0,
            value: self.scale,
        });
        panel
    }

    fn panel_event(&mut self, cx: &mut ToolContext, event: &PanelEvent) {
        match event {
            PanelEvent::Slider { id, value } if id == "bright" => {
                self.bright = value.clamp(0.0, RADIUS_LIMIT);
                self.dim = self.dim.max(self.bright);
            }
            PanelEvent::Slider { id, value } if id == "dim" => {
                self.dim = value.clamp(DIM.0, RADIUS_LIMIT);
                self.bright = self.bright.min(self.dim);
            }
            PanelEvent::Slider { id, value } if id == "sel-bright" || id == "sel-dim" => {
                self.set_radius(cx, id == "sel-bright", *value);
            }
            PanelEvent::SliderDone { id } if id == "sel-bright" || id == "sel-dim" => {
                self.finish_editing(cx);
            }
            PanelEvent::Slider { id, value } if id == "angle" => {
                self.angle = value.round().clamp(lights::MIN_BEAM, FULL_CIRCLE);
            }
            PanelEvent::Slider { id, value } if id == "rotation" => {
                self.rotation = value.round().rem_euclid(360.0);
            }
            PanelEvent::SliderDone { id } if id == "sel-angle" || id == "sel-rotation" => {
                self.finish_editing(cx);
            }
            PanelEvent::Slider { id, value } if id == "sel-angle" || id == "sel-rotation" => {
                if !self.editing {
                    cx.editor.begin_transaction("change light beam");
                    self.editing = true;
                }
                self.set_beam(cx, id == "sel-angle", value.round());
            }
            PanelEvent::Button { id } if id == "toggle" => {
                if let Some(id) = cx.selection.light() {
                    let result = lights::edit_light(cx.editor, id, |l| l.on = !l.on);
                    let on = cx.scene().light(id).is_some_and(|l| l.on);
                    cx.say(match result {
                        Ok(()) if on => "Light switched on".to_string(),
                        Ok(()) => "Light switched off".to_string(),
                        Err(e) => format!("Could not change the light: {e}"),
                    });
                }
            }
            PanelEvent::Menu { id, index } if id == "anim" => {
                self.animation = animation_at(self.animation, *index);
            }
            PanelEvent::Slider { id, value } if id == "anim-speed" || id == "anim-intensity" => {
                self.animation = animation_with(self.animation, id == "anim-speed", *value);
            }
            // Any other entry replaces an animation from the file MapSloth
            // doesn't know (ADR-0089); that one keeps it.
            PanelEvent::Menu { id, index } if id == "sel-anim" && *index != KEPT_ANIMATION => {
                if let Some(light) = cx.selection.light() {
                    let index = *index;
                    let result = lights::edit_light(cx.editor, light, |l| {
                        l.set_animation(animation_at(l.animation, index));
                    });
                    cx.say(match result {
                        Ok(()) => "Light changed".to_string(),
                        Err(e) => format!("Could not change the light: {e}"),
                    });
                }
            }
            PanelEvent::Slider { id, value }
                if id == "sel-anim-speed" || id == "sel-anim-intensity" =>
            {
                if let Some(light) = cx.selection.light() {
                    if !self.editing {
                        cx.editor.begin_transaction("change light animation");
                        self.editing = true;
                    }
                    let (speed, value) = (id == "sel-anim-speed", *value);
                    if let Err(e) = lights::edit_light(cx.editor, light, |l| {
                        l.set_animation(animation_with(l.animation, speed, value));
                    }) {
                        cx.say(format!("Could not change the light: {e}"));
                    }
                }
            }
            PanelEvent::SliderDone { id }
                if id == "sel-anim-speed" || id == "sel-anim-intensity" =>
            {
                self.finish_editing(cx);
            }
            PanelEvent::Slider { id, value } if id == "scale" => self.scale_all(cx, *value),
            PanelEvent::SliderDone { id } if id == "scale" => self.finish_scaling(cx),
            _ => {}
        }
    }

    // Without a selected light, a palette colour is for new lights; with
    // one, the host recolours it.
    fn color_picked(&mut self, cx: &mut ToolContext, color: Option<Color>) -> Handled {
        if cx.selection.light().is_some() {
            return Handled::No;
        }
        self.color = color;
        cx.say(match color {
            Some(c) => format!("New lights are {}", c.to_hex()),
            None => "New lights have a torch's colour".to_string(),
        });
        Handled::Yes
    }

    fn color_target(&self, view: &ToolView) -> Option<String> {
        view.selection
            .light()
            .is_none()
            .then(|| "A colour is for new lights".to_string())
    }

    fn settings(&self) -> ToolSettings {
        let mut s: ToolSettings = [
            ("bright".to_string(), self.bright.to_string()),
            ("dim".to_string(), self.dim.to_string()),
            ("angle".to_string(), self.angle.to_string()),
            ("rotation".to_string(), self.rotation.to_string()),
        ]
        .into();
        if let Some(c) = self.color {
            s.insert("color".into(), c.to_hex());
        }
        if let Some(a) = self.animation {
            s.insert("animation".into(), a.kind.key().into());
            s.insert("animationSpeed".into(), a.speed.to_string());
            s.insert("animationIntensity".into(), a.intensity.to_string());
        }
        s
    }

    fn restore(&mut self, settings: &ToolSettings) {
        let get = |key: &str| {
            settings
                .get(key)
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|v| v.is_finite())
        };
        if let (Some(bright), Some(dim)) = (get("bright"), get("dim")) {
            self.dim = dim.clamp(DIM.0, RADIUS_LIMIT);
            self.bright = bright.clamp(0.0, self.dim);
        }
        self.color = settings.get("color").and_then(|c| Color::from_hex(c));
        if let Some(angle) = get("angle") {
            self.angle = angle.clamp(lights::MIN_BEAM, FULL_CIRCLE);
        }
        if let Some(rotation) = get("rotation") {
            self.rotation = rotation.rem_euclid(360.0);
        }
        self.animation = settings
            .get("animation")
            .and_then(|k| LightAnimationKind::from_key(k))
            .map(|kind| {
                let level = |key: &str| get(key).map_or(5, |v| v.round().clamp(0.0, 10.0) as u8);
                LightAnimation {
                    kind,
                    speed: level("animationSpeed"),
                    intensity: level("animationIntensity"),
                }
                .clamped()
            });
    }
}

#[cfg(test)]
mod tests {
    use mapsloth_domain::{opaque::Opaque, scene::Scene};

    use super::*;
    use crate::testing::Harness;

    /// An animation from the file MapSloth doesn't know shows last and
    /// stays until another is picked (ADR-0089).
    #[test]
    fn an_animation_from_the_file_shows_until_another_is_picked() {
        let mut h = Harness::new();
        let mut tool = LightTool::default();
        h.click(&mut tool, 3.3, 4.8);
        let (id, _) = only_light(h.scene()).unwrap();
        lights::edit_light(&mut h.editor, id, |l| {
            l.opaque = Opaque::new("{}").with_unknown(Light::ANIMATION, "aurora");
        })
        .unwrap();
        h.selection.set_light(Some(id));
        let shown = |h: &Harness, tool: &LightTool| {
            h.panel(tool)
                .widgets
                .into_iter()
                .find_map(|w| match w {
                    Widget::Menu {
                        id,
                        options,
                        selected,
                    } if id == "sel-anim" => Some(options[selected].clone()),
                    _ => None,
                })
                .unwrap()
        };
        assert_eq!(shown(&h, &tool), "Animation: aurora (from the file)");
        let pick = |index| PanelEvent::Menu {
            id: "sel-anim".into(),
            index,
        };
        h.panel_event(&mut tool, pick(KEPT_ANIMATION));
        assert_eq!(
            h.scene()
                .light(id)
                .unwrap()
                .opaque
                .unknown(Light::ANIMATION),
            Some("aurora")
        );
        h.panel_event(&mut tool, pick(0));
        let light = h.scene().light(id).unwrap();
        assert_eq!(
            (light.animation, light.opaque.unknown(Light::ANIMATION)),
            (None, None)
        );
        assert_eq!(shown(&h, &tool), "Steady (no animation)");
    }

    /// The level's only light and its position.
    fn only_light(scene: &Scene) -> Option<(LightId, Point)> {
        let mut lights = scene.level_lights();
        let l = lights.next()?;
        lights.next().is_none().then_some((l.id, l.position))
    }

    #[test]
    fn a_click_places_a_light_on_half_cells_and_selects_it() {
        let mut h = Harness::new();
        let mut tool = LightTool::default();
        h.click(&mut tool, 3.3, 4.8);
        let (id, at) = only_light(h.scene()).unwrap();
        assert_eq!(at, Point::new(3.5, 5.0));
        assert_eq!(h.selection.light(), Some(id));
        assert!(h.editor.undo().unwrap());
        assert!(only_light(h.scene()).is_none());
    }

    #[test]
    fn new_lights_get_the_chosen_animation_and_the_selected_one_its_own() {
        let mut h = Harness::new();
        let mut tool = LightTool::default();
        let index = |k: LightAnimationKind| {
            LightAnimationKind::ALL
                .iter()
                .position(|a| *a == k)
                .unwrap()
                + 1
        };
        h.panel_event(
            &mut tool,
            PanelEvent::Menu {
                id: "anim".into(),
                index: index(LightAnimationKind::Flame),
            },
        );
        h.panel_event(
            &mut tool,
            PanelEvent::Slider {
                id: "anim-speed".into(),
                value: 8.2,
            },
        );
        h.click(&mut tool, 3.3, 4.8);
        let (id, _) = only_light(h.scene()).unwrap();
        let light = |h: &Harness| h.scene().light(id).unwrap().animation;
        assert_eq!(
            light(&h),
            Some(LightAnimation {
                kind: LightAnimationKind::Flame,
                speed: 8,
                intensity: 5
            })
        );
        // The selected light: another kind keeps speed and intensity.
        h.panel_event(
            &mut tool,
            PanelEvent::Menu {
                id: "sel-anim".into(),
                index: index(LightAnimationKind::Pulse),
            },
        );
        h.panel_event(
            &mut tool,
            PanelEvent::Slider {
                id: "sel-anim-intensity".into(),
                value: 2.0,
            },
        );
        h.panel_event(
            &mut tool,
            PanelEvent::SliderDone {
                id: "sel-anim-intensity".into(),
            },
        );
        assert_eq!(
            light(&h),
            Some(LightAnimation {
                kind: LightAnimationKind::Pulse,
                speed: 8,
                intensity: 2
            })
        );
        h.panel_event(
            &mut tool,
            PanelEvent::Menu {
                id: "sel-anim".into(),
                index: 0,
            },
        );
        assert_eq!(light(&h), None, "steady again");
        let mut again = LightTool::default();
        again.restore(&tool.settings());
        assert_eq!(again.animation, tool.animation, "kept for next time");
    }

    #[test]
    fn dragging_a_light_moves_it_in_one_undo_step() {
        let mut h = Harness::new();
        let mut tool = LightTool::default();
        h.click(&mut tool, 3.0, 3.0);
        h.drag_from(&mut tool, (3.0, 3.0), (6.2, 7.0));
        let (_, at) = only_light(h.scene()).unwrap();
        assert_eq!(at, Point::new(6.0, 7.0));
        assert!(h.editor.undo().unwrap());
        assert_eq!(only_light(h.scene()).unwrap().1, Point::new(3.0, 3.0));
    }

    #[test]
    fn escape_while_dragging_puts_the_light_back() {
        let mut h = Harness::new();
        let mut tool = LightTool::default();
        h.click(&mut tool, 3.0, 3.0);
        let (a, b) = (h.at(3.0, 3.0), h.at(8.0, 8.0));
        h.press(&mut tool, a);
        h.drag(&mut tool, b);
        assert_eq!(tool.key(&mut h.cx(), ToolKey::Escape), Handled::Yes);
        h.release(&mut tool, b);
        assert_eq!(only_light(h.scene()).unwrap().1, Point::new(3.0, 3.0));
        assert_eq!(
            tool.key(&mut h.cx(), ToolKey::Escape),
            Handled::No,
            "nothing to cancel"
        );
    }

    #[test]
    fn the_panel_edits_the_selected_lights_radii_shown_in_feet() {
        let mut h = Harness::new();
        let mut tool = LightTool::default();
        h.click(&mut tool, 3.0, 3.0);
        h.panel_event(
            &mut tool,
            PanelEvent::Slider {
                id: "sel-dim".into(),
                value: 10.0,
            },
        );
        h.panel_event(
            &mut tool,
            PanelEvent::SliderDone {
                id: "sel-dim".into(),
            },
        );
        let id = h.selection.light().unwrap();
        assert_eq!(h.scene().light(id).unwrap().dim, 10.0);
        let panel = h.panel(&tool);
        let shown = panel.widgets.iter().find_map(|w| match w {
            Widget::Number {
                id, value, scale, ..
            } if id == "sel-dim" => Some(value * scale),
            _ => None,
        });
        assert_eq!(shown, Some(50.0), "10 cells = 50 ft");
        assert!(h.editor.undo().unwrap());
        assert_eq!(h.scene().light(id).unwrap().dim, 8.0, "one undo step");
    }

    #[test]
    fn new_lights_take_the_panels_radii_and_colour() {
        let mut h = Harness::new();
        let mut tool = LightTool::default();
        h.panel_event(
            &mut tool,
            PanelEvent::Slider {
                id: "dim".into(),
                value: 3.0,
            },
        );
        let blue = Color::rgb(0, 0, 200);
        assert_eq!(tool.color_picked(&mut h.cx(), Some(blue)), Handled::Yes);
        h.click(&mut tool, 3.0, 3.0);
        let light = h.scene().level_lights().next().unwrap().clone();
        assert_eq!((light.dim, light.bright, light.color), (3.0, 3.0, blue));
        // With the light selected, the palette is the host's (recolours it).
        assert_eq!(tool.color_picked(&mut h.cx(), Some(blue)), Handled::No);
        assert!(h.editor.undo().unwrap());
        assert!(h.scene().level_lights().next().is_none(), "one undo step");
        let mut again = LightTool::default();
        again.restore(&tool.settings());
        assert_eq!((again.dim, again.color), (3.0, Some(blue)));
    }

    #[test]
    fn a_beam_is_set_in_the_panel_and_turned_with_the_wheel() {
        let mut h = Harness::new();
        let mut tool = LightTool::default();
        let ids = |panel: &Panel| -> Vec<String> {
            panel
                .widgets
                .iter()
                .filter_map(|w| match w {
                    Widget::Number { id, .. } => Some(id.clone()),
                    _ => None,
                })
                .collect()
        };
        assert!(
            ids(&h.panel(&tool)).contains(&"rotation".to_string()),
            "always there, so a dragged slider stays put"
        );
        h.panel_event(
            &mut tool,
            PanelEvent::Slider {
                id: "angle".into(),
                value: 60.0,
            },
        );
        let shift = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        assert_eq!(tool.wheel(&mut h.cx(), -120.0, shift), Handled::Yes);
        h.click(&mut tool, 3.0, 3.0);
        let id = h.selection.light().unwrap();
        let light = h.scene().light(id).unwrap().clone();
        assert_eq!((light.angle, light.rotation), (60.0, 315.0));
        assert!(ids(&h.panel(&tool)).contains(&"sel-rotation".to_string()));
        // With a light selected, the wheel turns it, one undo step a turn.
        tool.wheel(&mut h.cx(), 120.0, shift);
        assert_eq!(h.scene().light(id).unwrap().rotation, 0.0);
        assert!(h.editor.undo().unwrap());
        assert_eq!(h.scene().light(id).unwrap().rotation, 315.0);
        for value in [90.0, 120.0] {
            h.panel_event(
                &mut tool,
                PanelEvent::Slider {
                    id: "sel-angle".into(),
                    value,
                },
            );
        }
        h.panel_event(
            &mut tool,
            PanelEvent::SliderDone {
                id: "sel-angle".into(),
            },
        );
        assert_eq!(h.scene().light(id).unwrap().angle, 120.0);
        assert!(h.editor.undo().unwrap());
        assert_eq!(h.scene().light(id).unwrap().angle, 60.0, "one undo step");
        let mut again = LightTool::default();
        again.restore(&tool.settings());
        assert_eq!((again.angle, again.rotation), (60.0, 315.0));
    }

    #[test]
    fn scaling_all_lights_is_one_undo_step() {
        let mut h = Harness::new();
        let mut tool = LightTool::default();
        h.click(&mut tool, 3.0, 3.0);
        let id = h.selection.light().unwrap();
        let dim = h.scene().light(id).unwrap().dim;
        for value in [0.5, 1.0] {
            h.panel_event(
                &mut tool,
                PanelEvent::Slider {
                    id: "scale".into(),
                    value,
                },
            );
        }
        h.panel_event(&mut tool, PanelEvent::SliderDone { id: "scale".into() });
        assert_eq!(h.scene().light(id).unwrap().dim, dim * 2.0);
        assert!(h.editor.undo().unwrap());
        assert_eq!(h.scene().light(id).unwrap().dim, dim);
    }
}
