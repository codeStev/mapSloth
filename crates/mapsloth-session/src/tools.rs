//! Hosting the tools on the plugin API (ADR-0036): which tool is active,
//! and pointer input, keys, panel changes and picks routed to it.

use std::collections::BTreeMap;

use mapsloth_application::{camera::Camera, selection::SelectionColor};
use mapsloth_domain::{
    color::Color,
    geometry::{Point, Rect},
    id::ObjectId,
    scene::ContentHash,
};
use mapsloth_plugin_api::{
    Button, Cursor, Drops, Handled, Modifiers, Panel, PanelEvent, PointerEvent, PointerKind,
    PointerPhase, Shape, Tool, ToolContext, ToolKey, ToolSettings, ToolView, Widget,
};

use crate::{Context, Event, Session, ViewContext};

/// The tool Esc leads back to and new maps start with.
pub const SELECT_TOOL: &str = "mapsloth.select";
/// The tool picking an asset switches to unless the active tool uses it.
pub const PLACE_TOOL: &str = "mapsloth.place";

/// A tool as menus, docks and shortcuts show it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ToolInfo {
    /// Its id, e.g. `mapsloth.wall`.
    pub id: String,
    /// Its name, e.g. `Wall`.
    pub name: String,
    /// The key that switches to it.
    pub shortcut: Option<char>,
    /// The group it belongs to (empty: none).
    pub group: String,
    /// Its icon as SVG path data (empty: none).
    pub icon: String,
    /// How it works, for the status bar.
    pub hint: String,
    /// What a finger switches on over the map, as it can't hold Shift or
    /// the pen's button (ADR-0139).
    pub touch_switch: Option<String>,
    /// The library category its assets come from (empty: any).
    pub asset_category: String,
    /// The cursor over the map.
    pub cursor: Cursor,
    /// Whether its pointer is a brush rather than a token.
    pub is_brush: bool,
}

/// The tool panel shown: the active tool's, or the one of the tool editing
/// the selected element.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ToolPanel {
    /// The tool it belongs to (stays the same while that tool's panel shows).
    pub tool: usize,
    /// Whether it is shown for the selected element (only its
    /// [`Panel::inspected`] part shows) rather than for the active tool.
    pub inspects: bool,
    /// The whole panel.
    pub panel: Panel,
}

/// A pointer event on the map, in logical pixels of the map area.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct PointerInput {
    /// What the pointer did.
    pub phase: PointerPhase,
    /// Where, in the map area.
    pub screen: Point,
    /// Shift held.
    pub shift: bool,
    /// Ctrl held.
    pub ctrl: bool,
    /// A pen's pressure, 0 to 1 (`None`: the pointer doesn't say).
    pub pressure: Option<f32>,
    /// What the pointer is: mouse, finger, pen or its eraser (ADR-0103).
    pub kind: PointerKind,
}

/// The tools and which one is active.
pub(crate) struct Tools {
    list: Vec<Box<dyn Tool>>,
    /// The tool that got the last `activate`.
    active: Option<usize>,
    /// The tools left before it, the last one first (their ids).
    recent: Vec<String>,
    /// The prefab just saved from the selection and the objects it was
    /// saved from: for the tool that stamps prefabs, once switched to.
    saved_prefab: Option<(String, Vec<ObjectId>)>,
    /// The map the tools last worked on.
    generation: Option<u64>,
    /// The last pointer was a finger (pick distances a finger's size).
    pub(crate) finger: bool,
    /// The pointer is down.
    pub(crate) pressed: bool,
    /// Where on the map it was put down or lifted last.
    pub(crate) touched: Option<Point>,
    /// How much of the map area's right went to a panel since.
    pub(crate) covered: f64,
    /// The UI is a touch UI: tools word their texts for it (ADR-0109).
    pub(crate) touch: bool,
}

impl Tools {
    pub(crate) fn new(list: Vec<Box<dyn Tool>>) -> Self {
        Self {
            list,
            finger: false,
            pressed: false,
            touched: None,
            covered: 0.0,
            touch: false,
            active: None,
            recent: Vec::new(),
            saved_prefab: None,
            generation: None,
        }
    }

    fn index(&self, id: &str) -> Option<usize> {
        self.list.iter().position(|t| t.id() == id)
    }
}

/// The value typed into number widget `id` among `widgets` (rows
/// included): in the tool's unit (the shown value divided by the widget's
/// scale), at least its minimum and at most its limit, if `text` is a
/// number (a decimal comma works too).
pub fn typed_value(widgets: &[Widget], id: &str, text: &str) -> Option<f64> {
    let typed = text.trim().replace(',', ".").parse::<f64>().ok()?;
    if !typed.is_finite() {
        return None;
    }
    widgets.iter().find_map(|w| match w {
        Widget::Number {
            id: wid,
            min,
            limit,
            scale,
            ..
        } if wid == id => {
            let value = typed / scale.abs().max(f64::EPSILON);
            Some(value.clamp(*min, limit.max(*min)))
        }
        Widget::Row(inner) => typed_value(inner, id, text),
        _ => None,
    })
}

/// Where widget `w` takes assets dropped from the library.
pub fn drops(w: &Widget) -> Drops {
    match w {
        Widget::Assets { drops, .. } | Widget::Swatches { drops, .. } => *drops,
        _ => Drops::None,
    }
}

impl Session {
    /// A read-only view of the state the tools see (none before the first
    /// frame, when the view's size is unknown).
    fn view<'a>(&'a self, cx: &'a ViewContext<'a>) -> Option<ToolView<'a>> {
        Some(ToolView {
            scene: self.document.scene(),
            selection: &self.selection,
            camera: self.camera?,
            view_size: cx.view_size,
            snap: cx.snap,
            assets: cx.assets,
            picked_asset: self.library.picked_asset(),
            color: self.color,
            target_layer: self.document.object_layer().ok(),
            finger: self.tools.finger,
            touch: self.tools.touch,
        })
    }

    /// Whether the UI is used by touch and pen (Android): tools and the
    /// session word their texts for it (ADR-0109).
    pub fn set_touch(&mut self, touch: bool) {
        self.tools.touch = touch;
    }

    /// Whether texts are worded for touch.
    pub fn touch(&self) -> bool {
        self.tools.touch
    }

    /// The tools, in the order they were given.
    pub fn tools(&self) -> Vec<ToolInfo> {
        (0..self.tools.list.len()).map(|i| self.info(i)).collect()
    }

    fn info(&self, i: usize) -> ToolInfo {
        let t = &self.tools.list[i];
        ToolInfo {
            id: t.id().into(),
            name: t.name().into(),
            shortcut: t.shortcut(),
            group: t.group().into(),
            icon: t.icon().into(),
            hint: if self.tools.touch {
                t.touch_hint()
            } else {
                t.hint()
            }
            .into(),
            touch_switch: t.touch_switch().map(Into::into),
            asset_category: t.asset_category().into(),
            cursor: t.cursor(),
            is_brush: t.is_brush(),
        }
    }

    /// The active tool.
    pub fn active_tool(&self) -> Option<ToolInfo> {
        self.tools.active.map(|i| self.info(i))
    }

    /// The tools used before the active one, the last one first (their ids).
    pub(crate) fn recent_tools(&self) -> &[String] {
        &self.tools.recent
    }

    /// Whether the Select tool is active.
    pub fn in_select(&self) -> bool {
        self.active_id() == Some(SELECT_TOOL)
    }

    fn active_id(&self) -> Option<&str> {
        self.tools.active.map(|i| self.tools.list[i].id())
    }

    /// What the tools see, for drawing their overlay (none before the
    /// first frame).
    pub fn tool_view<'a>(&'a self, cx: &'a ViewContext<'a>) -> Option<ToolView<'a>> {
        self.view(cx)
    }

    /// Whether the active tool is drawing something that Enter finishes,
    /// Delete takes a point back from and Esc cancels (a touch UI shows
    /// buttons for them).
    pub fn drafting(&self) -> bool {
        self.tools
            .active
            .is_some_and(|i| self.tools.list[i].drafting())
    }

    /// The active tool's overlay.
    pub fn overlay(&self, view: &ToolView) -> Vec<Shape> {
        self.tools
            .active
            .map(|i| self.tools.list[i].overlay(view))
            .unwrap_or_default()
    }

    /// What the map shows over the art, in the map area's logical pixels
    /// for a UI that draws it as it is (Android): the session's marks
    /// ([`Session::map_marks`], Wall check's with `wall_check`), then the
    /// active tool's overlay. Positions, radii, rectangles and guides on
    /// the screen; an image's `origin` and `size` in pixels too (its
    /// picture and turn as they are).
    pub fn screen_overlay(&self, cx: &ViewContext, wall_check: bool) -> Vec<Shape> {
        let Some(view) = self.view(cx) else {
            return Vec::new();
        };
        let zoom = view.camera.zoom;
        let s = |p: Point| view.to_screen(p);
        let rect = |r: Rect| Rect::spanning(s(r.min), s(r.max));
        let scaled = |p: Point| Point::new(p.x * zoom, p.y * zoom);
        let mut shapes = self.map_marks(wall_check);
        shapes.extend(self.overlay(&view));
        shapes
            .into_iter()
            .map(|shape| match shape {
                Shape::Line {
                    points,
                    closed,
                    style,
                } => Shape::Line {
                    points: points.into_iter().map(s).collect(),
                    closed,
                    style,
                },
                Shape::Dots { points, style } => Shape::Dots {
                    points: points.into_iter().map(s).collect(),
                    style,
                },
                Shape::Circle {
                    center,
                    radius,
                    style,
                } => Shape::Circle {
                    center: s(center),
                    radius: radius * zoom,
                    style,
                },
                Shape::Rect { rect: r, style } => Shape::Rect {
                    rect: rect(r),
                    style,
                },
                Shape::Label { at, text } => Shape::Label { at: s(at), text },
                Shape::Handles { rect: r } => Shape::Handles { rect: rect(r) },
                Shape::Guide { vertical, at } => {
                    let q = s(Point::new(at, at));
                    Shape::Guide {
                        vertical,
                        at: if vertical { q.x } else { q.y },
                    }
                }
                Shape::Image {
                    picture,
                    at,
                    origin,
                    size,
                    rotation,
                } => Shape::Image {
                    picture,
                    at: s(at),
                    origin: scaled(origin),
                    size: scaled(size),
                    rotation,
                },
            })
            .collect()
    }

    /// The panel shown: the active tool's, or for a tool without one (the
    /// Select tool) the panel of the tool editing the selected element.
    /// None before the first frame.
    pub fn panel(&self, cx: &ViewContext) -> Option<ToolPanel> {
        let view = self.view(cx)?;
        let active = self.tools.active?;
        let own = self.tools.list[active].panel(&view);
        if !own.is_empty() {
            return Some(ToolPanel {
                tool: active,
                inspects: false,
                panel: own,
            });
        }
        let element = view.selection.element()?;
        let tool = self.tools.list.iter().position(|t| t.inspects(element))?;
        Some(ToolPanel {
            tool,
            inspects: true,
            panel: self.tools.list[tool].panel(&view),
        })
    }

    /// What picking a palette colour does now, for the line under the
    /// palette.
    pub fn palette_hint(&self, cx: &ViewContext) -> String {
        let own = self.tools.active.and_then(|i| {
            let view = self.view(cx)?;
            self.tools.list[i].color_target(&view)
        });
        if let Some(text) = own {
            return text;
        }
        if self.selection.light().is_some() {
            return "A colour recolours the selected light".into();
        }
        match self.selection.ids().len() {
            0 => "A colour is for new objects".into(),
            1 => "A colour recolours the selected object and new ones".into(),
            n => format!("A colour recolours the {n} selected objects and new ones"),
        }
    }

    /// The colour marked in the palette: that of what the tool colours,
    /// else the one new objects get.
    pub fn palette_color(&self, cx: &ViewContext) -> SelectionColor {
        self.tools
            .active
            .and_then(|i| self.tools.list[i].color_shown(&self.view(cx)?))
            .unwrap_or(SelectionColor::One(self.color))
    }

    /// Every tool's options worth keeping, for the settings file.
    pub fn tool_settings(&self) -> BTreeMap<String, ToolSettings> {
        self.tools
            .list
            .iter()
            .map(|t| (t.id().to_string(), t.settings()))
            .filter(|(_, options)| !options.is_empty())
            .collect()
    }

    /// Takes over options from the settings file.
    pub fn restore_tool_settings(&mut self, options: &BTreeMap<String, ToolSettings>) {
        for tool in &mut self.tools.list {
            if let Some(o) = options.get(tool.id()) {
                tool.restore(o);
            }
        }
    }

    /// Runs `f` with tool `index` and a context onto the state; on another
    /// map, the drafts of the old one are dropped first.
    fn run<R>(
        &mut self,
        index: usize,
        cx: &mut Context,
        f: impl FnOnce(&mut dyn Tool, &mut ToolContext) -> R,
    ) -> R {
        let generation = self.document.generation();
        if self.tools.generation != Some(generation) {
            let first = self.tools.generation.is_none();
            self.tools.generation = Some(generation);
            if !first {
                for i in 0..self.tools.list.len() {
                    self.with_tool(i, cx, |tool, tcx| tool.deactivate(tcx));
                }
            }
        }
        self.with_tool(index, cx, f)
    }

    fn with_tool<R>(
        &mut self,
        index: usize,
        cx: &mut Context,
        f: impl FnOnce(&mut dyn Tool, &mut ToolContext) -> R,
    ) -> R {
        // Out of the list while it runs, so that the rest can be lent.
        let mut list = std::mem::take(&mut self.tools.list);
        let result = self.with_tool_context(cx, |tcx| f(list[index].as_mut(), tcx));
        self.tools.list = list;
        result
    }

    /// Lends `f` the state as tools get it, and does what it asks.
    pub(crate) fn with_tool_context<R>(
        &mut self,
        cx: &mut Context,
        f: impl FnOnce(&mut ToolContext) -> R,
    ) -> R {
        // Before the first frame the view's size is unknown: tools get a
        // stand-in camera, and the first frame fits the map as usual.
        let fitted = self.camera.is_some();
        let mut camera = self.camera.unwrap_or_default();
        let target_layer = self.document.object_layer().ok();
        let (mut status, mut door, mut sound) = (String::new(), None, None);
        let mut saved = None;
        let mut tcx = ToolContext {
            editor: self.document.editor_mut(),
            selection: &mut self.selection,
            camera: &mut camera,
            ids: cx.ids,
            view_size: cx.view_size,
            snap: cx.snap,
            assets: cx.assets,
            picked_asset: self.library.picked_asset(),
            color: self.color,
            target_layer,
            finger: self.tools.finger,
            touch: self.tools.touch,
            status: &mut status,
            preview_door: &mut door,
            preview_sound: &mut sound,
            saved_prefab: &mut saved,
        };
        let result = f(&mut tcx);
        if fitted || camera != Camera::default() {
            self.camera = Some(camera);
        }
        if !status.is_empty() {
            self.set_status(status);
        }
        if let Some(door) = door {
            self.preview_door(door);
        }
        if let Some(sound) = sound {
            self.events.push_back(Event::PreviewSound(sound));
        }
        if let Some(key) = saved {
            self.tools.saved_prefab = Some((key, self.selection.ids().to_vec()));
        }
        result
    }

    /// Puts a mod's tools behind the others.
    pub(crate) fn add_tools(&mut self, tools: Vec<Box<dyn Tool>>) {
        self.tools.list.extend(tools);
    }

    /// Takes out the tools whose ids start with `prefix`; from an active
    /// one, back to Select.
    pub(crate) fn remove_tools(&mut self, prefix: &str, cx: &mut Context) {
        if self.active_id().is_some_and(|id| id.starts_with(prefix)) {
            self.leave_tool(cx);
        }
        let active = self.active_id().map(str::to_owned);
        self.tools.list.retain(|t| !t.id().starts_with(prefix));
        self.tools.recent.retain(|id| !id.starts_with(prefix));
        self.tools.active = active.and_then(|id| self.tools.index(&id));
    }

    /// The panel shown, seen from the dispatch context.
    fn current_panel(&self, cx: &Context) -> Option<ToolPanel> {
        self.panel(&cx.look())
    }

    /// Switches to tool `id`; `No` if it is active already or unknown.
    pub(crate) fn select_tool(&mut self, id: &str, cx: &mut Context) -> Handled {
        let new = self.tools.index(id);
        if new.is_none() || new == self.tools.active {
            return Handled::No;
        }
        if let Some(old) = self.tools.active.take() {
            self.run(old, cx, |tool, tcx| {
                tool.leave(tcx);
                tool.deactivate(tcx);
            });
            let left = self.tools.list[old].id().to_string();
            self.tools.recent.retain(|id| *id != left);
            self.tools.recent.insert(0, left);
        }
        if let Some(i) = new {
            self.run(i, cx, |tool, tcx| tool.activate(tcx));
        }
        self.tools.active = new;
        self.keep_selection();
        self.tool_category_changed();
        // How the tool works, until it says something itself.
        if let Some(i) = new {
            let hint = self.info(i).hint;
            self.set_status(hint);
            self.show_library_for(i, cx);
        }
        Handled::Yes
    }

    /// Opens the library's tab the tool at `i` picks from, and hands a
    /// prefab saved since to the tool that stamps them.
    fn show_library_for(&mut self, i: usize, cx: &mut Context) {
        let tool = self.tools.list[i].as_ref();
        if tool.takes_prefabs() {
            self.events.push_back(Event::ShowStamps(true));
            // Something else selected since is what the user means to save.
            if let Some((key, from)) = self.tools.saved_prefab.take()
                && (self.selection.ids().is_empty() || self.selection.ids() == from)
            {
                self.run(i, cx, |tool, tcx| tool.prefab_picked(tcx, &key));
            }
        } else if !tool.asset_category().is_empty() {
            self.events.push_back(Event::ShowStamps(false));
        }
    }

    /// The key of the stamp the active tool places, marked in the library.
    pub fn stamp_picked(&self) -> Option<&str> {
        let i = self.tools.active?;
        self.tools.list[i].picked_prefab()
    }

    /// After switching tools: what was selected only stays where the new
    /// tool works on it (objects for Select and Stamp, a wall for Wall, …).
    fn keep_selection(&mut self) {
        let tool = self.tools.active.map(|i| self.tools.list[i].as_ref());
        let keep_objects = tool.is_some_and(|t| t.keeps_objects());
        let keep_element = self
            .selection
            .element()
            .is_some_and(|e| tool.is_some_and(|t| t.keeps(e)));
        if !keep_objects {
            self.selection.clear();
        }
        if !keep_element {
            self.selection.clear_element();
        }
    }

    pub(crate) fn tool_shortcut(&mut self, key: char, cx: &mut Context) -> Handled {
        let Some(id) = self
            .tools
            .list
            .iter()
            .find(|t| t.shortcut() == Some(key))
            .map(|t| t.id().to_string())
        else {
            return Handled::No;
        };
        self.select_tool(&id, cx);
        Handled::Yes
    }

    /// Back to the Select tool; `No` if it is active already.
    pub(crate) fn leave_tool(&mut self, cx: &mut Context) -> Handled {
        if self.in_select() {
            return Handled::No;
        }
        self.select_tool(SELECT_TOOL, cx)
    }

    /// Switches to the tool that stamps prefabs (unless it is active);
    /// `No` if there is none.
    pub(crate) fn open_prefab_tool(&mut self, cx: &mut Context) -> Option<usize> {
        if let Some(i) = self.tools.active
            && self.tools.list[i].takes_prefabs()
        {
            return Some(i);
        }
        let i = self.tools.list.iter().position(|t| t.takes_prefabs())?;
        let id = self.tools.list[i].id().to_string();
        self.select_tool(&id, cx);
        Some(i)
    }

    pub(crate) fn prefab_picked(&mut self, key: &str, cx: &mut Context) -> Handled {
        let Some(i) = self.open_prefab_tool(cx) else {
            self.set_status("No tool stamps prefabs".into());
            return Handled::No;
        };
        self.run(i, cx, |tool, tcx| tool.prefab_picked(tcx, key));
        Handled::Yes
    }

    pub(crate) fn pointer(&mut self, input: PointerInput, cx: &mut Context) -> Handled {
        let Some(index) = self.tools.active else {
            return Handled::No;
        };
        if input.phase == PointerPhase::Press
            && let Some(ToolPanel {
                tool,
                inspects: true,
                ..
            }) = self.current_panel(cx)
            && tool != index
        {
            // The tool editing the selection finishes what is open (typing).
            self.run(tool, cx, |tool, tcx| tool.deactivate(tcx));
        }
        self.tools.finger = input.kind == PointerKind::Touch;
        let camera = *self.fitted_camera(cx.view_size);
        let event = PointerEvent {
            phase: input.phase,
            button: Button::Left,
            world: camera.screen_to_world(input.screen, cx.view_size),
            screen: input.screen,
            modifiers: Modifiers {
                shift: input.shift,
                ctrl: input.ctrl,
                alt: false,
            },
            pressure: input.pressure,
            kind: input.kind,
        };
        if matches!(input.phase, PointerPhase::Press | PointerPhase::Release) {
            self.tools.pressed = input.phase == PointerPhase::Press;
            self.tools.touched = Some(event.world);
        }
        self.run(index, cx, |tool, tcx| tool.pointer(tcx, &event));
        if input.phase == PointerPhase::Release {
            self.uncover(cx.view_size.x);
        }
        Handled::Yes
    }

    pub(crate) fn tool_key(&mut self, key: ToolKey, cx: &mut Context) -> Handled {
        let Some(index) = self.tools.active else {
            return Handled::No;
        };
        self.run(index, cx, |tool, tcx| tool.key(tcx, key))
    }

    pub(crate) fn mouse_wheel(
        &mut self,
        delta: f64,
        modifiers: Modifiers,
        cx: &mut Context,
    ) -> Handled {
        let Some(index) = self.tools.active else {
            return Handled::No;
        };
        self.run(index, cx, |tool, tcx| tool.wheel(tcx, delta, modifiers))
    }

    /// Lets the active tool and the one editing the selection finish an
    /// open edit (typing in a panel, a drag) before undo or panning.
    /// Drafts that haven't changed the map yet (a portal entrance, wall
    /// points) stay.
    pub(crate) fn settle(&mut self, cx: &mut Context) {
        if !self.document.editor().in_transaction() {
            return;
        }
        let active = self.tools.active;
        let inspecting = self.current_panel(cx).map(|p| p.tool);
        if let Some(i) = active {
            self.run(i, cx, |tool, tcx| tool.deactivate(tcx));
        }
        if let Some(i) = inspecting
            && Some(i) != active
        {
            self.run(i, cx, |tool, tcx| tool.deactivate(tcx));
        }
    }

    pub(crate) fn color_picked(&mut self, color: Option<Color>, cx: &mut Context) -> Handled {
        let Some(index) = self.tools.active else {
            return Handled::No;
        };
        self.run(index, cx, |tool, tcx| tool.color_picked(tcx, color))
    }

    /// The asset picked in the library went to the active tool: `Yes` if it works
    /// with it (else the UI switches to placing it). Tools whose panel takes
    /// assets dropped from the library keep going too: the picked asset is
    /// what the user drags there.
    pub(crate) fn asset_picked(&mut self, asset: &ContentHash, cx: &mut Context) -> Handled {
        let Some(index) = self.tools.active else {
            return Handled::No;
        };
        if self.run(index, cx, |tool, tcx| tool.asset_picked(tcx, asset)) == Handled::Yes {
            return Handled::Yes;
        }
        let look = cx.look();
        let takes_drops = self.view(&look).is_some_and(|v| {
            self.tools.list[index]
                .panel(&v)
                .widgets
                .iter()
                .any(|w| drops(w) != Drops::None)
        });
        if takes_drops {
            Handled::Yes
        } else {
            Handled::No
        }
    }

    /// A panel change, for the tool whose panel shows.
    pub(crate) fn panel_event(&mut self, event: &PanelEvent, cx: &mut Context) -> Handled {
        let Some(panel) = self.current_panel(cx) else {
            return Handled::No;
        };
        self.run(panel.tool, cx, |tool, tcx| tool.panel_event(tcx, event));
        Handled::Yes
    }

    /// `text` typed into number widget `id`: the tool gets the value as if
    /// the slider was dragged there and let go. `No` if it isn't a number.
    pub(crate) fn panel_number(&mut self, id: &str, text: &str, cx: &mut Context) -> Handled {
        let value = self
            .current_panel(cx)
            .and_then(|p| typed_value(&p.panel.widgets, id, text));
        let Some(value) = value else {
            self.set_status("Enter a number".into());
            return Handled::No;
        };
        let id = id.to_string();
        self.panel_event(
            &PanelEvent::Slider {
                id: id.clone(),
                value,
            },
            cx,
        );
        self.panel_event(&PanelEvent::SliderDone { id }, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(id: &str, scale: f64) -> Widget {
        Widget::Number {
            id: id.into(),
            label: String::new(),
            min: 1.0,
            max: 10.0,
            limit: 100.0,
            value: 2.0,
            scale,
            unit: String::new(),
        }
    }

    #[test]
    fn typed_numbers_are_scaled_clamped_and_found_in_rows() {
        let widgets = [Widget::Row(vec![number("w", 5.0)]), number("n", 1.0)];
        assert_eq!(typed_value(&widgets, "w", "10"), Some(2.0));
        assert_eq!(typed_value(&widgets, "n", "2,5"), Some(2.5));
        assert_eq!(typed_value(&widgets, "n", "1000"), Some(100.0));
        assert_eq!(typed_value(&widgets, "n", "0"), Some(1.0));
        assert_eq!(typed_value(&widgets, "n", "x"), None);
        assert_eq!(typed_value(&widgets, "n", "inf"), None);
        assert_eq!(typed_value(&widgets, "other", "3"), None);
    }
}
