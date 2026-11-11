//! Hosts the tools on the plugin API (ADR-0036): routes pointer events,
//! keys and panel changes to them, and draws their overlays and panels.
//! Tools not moved yet are still handled by `input.rs`.

use std::{cell::RefCell, collections::BTreeMap, fmt::Write, rc::Rc};

use mapsloth_application::snap::{SnapMode, SnapSettings};
use mapsloth_domain::geometry::Point;
use mapsloth_plugin_api::{
    Button, Handled, Modifiers, PanelEvent, PointerEvent, PointerPhase, Shape, Style, Tool,
    ToolContext, ToolKey, ToolView, Widget,
};
use slint::{Model, ModelRc, SharedString, VecModel};

use crate::{
    MainWindow, Shared, State,
    generated::{PanelItem, PanelWidget, Tool as ToolKind},
    with_state,
};

/// How close (logical pixels) other objects' edges attract.
const SNAP_REACH: f64 = 10.0;

/// Ids of the tools on the plugin API by toolbar entry.
fn id_of(kind: ToolKind) -> Option<&'static str> {
    match kind {
        ToolKind::Pan => Some("mapsloth.pan"),
        ToolKind::Door => Some("mapsloth.door"),
        ToolKind::Light => Some("mapsloth.light"),
        ToolKind::Note => Some("mapsloth.note"),
        _ => None,
    }
}

/// The tools on the plugin API and what the host tracks around them.
pub struct Hosted {
    tools: Vec<Box<dyn Tool>>,
    /// The tool that got the last `activate`.
    active: Option<usize>,
    /// The text field being typed into (its changes aren't pushed back
    /// until typing ends, so the cursor stays put).
    typing: Option<String>,
    /// The tool and widgets last pushed to the panel; `None` entries are
    /// pushed again on the next refresh.
    shown: RefCell<(Option<usize>, Vec<Option<Widget>>)>,
    model: Rc<VecModel<PanelWidget>>,
}

impl Hosted {
    /// Hosts `tools`.
    pub fn new(tools: Vec<Box<dyn Tool>>) -> Self {
        Self {
            tools,
            active: None,
            typing: None,
            shown: RefCell::new((None, Vec::new())),
            model: Rc::new(VecModel::default()),
        }
    }

    fn index(&self, kind: ToolKind) -> Option<usize> {
        let id = id_of(kind)?;
        self.tools.iter().position(|t| t.id() == id)
    }
}

/// Snapping as set in the toolbar, without Ctrl.
fn snap(ui: &MainWindow, zoom: f64) -> SnapSettings {
    SnapSettings {
        mode: usize::try_from(ui.get_snap_mode())
            .ok()
            .and_then(|i| SnapMode::ALL.get(i).copied())
            .unwrap_or_default(),
        objects: ui.get_snap_objects(),
        threshold: SNAP_REACH / zoom,
    }
}

/// Runs `f` with tool `index` and a context onto the state.
fn run<R>(
    ui: &MainWindow,
    s: &mut State,
    index: usize,
    f: impl FnOnce(&mut dyn Tool, &mut ToolContext) -> R,
) -> R {
    let zoom = s.camera().zoom;
    let snap = snap(ui, zoom);
    let State {
        hosted,
        document,
        selection,
        camera,
        services,
        assets,
        selected_asset,
        color,
        status,
        map_size,
        ..
    } = s;
    let mut cx = ToolContext {
        editor: document.editor_mut(),
        selection,
        camera: camera.get_or_insert_with(Default::default),
        ids: services.ids.as_mut(),
        view_size: *map_size,
        snap,
        assets: assets.as_ref(),
        picked_asset: selected_asset.as_ref(),
        color: *color,
        status,
    };
    f(hosted.tools[index].as_mut(), &mut cx)
}

/// Runs `f` with tool `index` and a view onto the state (none before the
/// first frame).
fn view<R>(
    ui: &MainWindow,
    s: &State,
    index: usize,
    f: impl FnOnce(&dyn Tool, &ToolView) -> R,
) -> Option<R> {
    let camera = s.camera?;
    let view = ToolView {
        scene: s.document.scene(),
        selection: &s.selection,
        camera,
        view_size: s.map_size,
        snap: snap(ui, camera.zoom),
        assets: s.assets.as_ref(),
        picked_asset: s.selected_asset.as_ref(),
        color: s.color,
    };
    Some(f(s.hosted.tools[index].as_ref(), &view))
}

/// Whether the active toolbar tool is on the plugin API.
pub fn is_active(ui: &MainWindow, s: &State) -> bool {
    s.hosted.index(ui.get_tool()).is_some()
}

/// The tool whose panel shows: the active one, or in the Select tool the
/// one that edits the selected element. `true` = it inspects.
fn panel_tool(ui: &MainWindow, s: &State) -> Option<(usize, bool)> {
    let kind = ui.get_tool();
    if let Some(i) = s.hosted.index(kind) {
        return Some((i, false));
    }
    let element = s.selection.element().filter(|_| kind == ToolKind::Select)?;
    s.hosted
        .tools
        .iter()
        .position(|t| t.inspects(element))
        .map(|i| (i, true))
}

/// A pointer event on the map for the active tool.
pub fn pointer(
    ui: &MainWindow,
    s: &mut State,
    phase: PointerPhase,
    screen: Point,
    shift: bool,
    ctrl: bool,
) {
    let Some(index) = s.hosted.index(ui.get_tool()) else {
        return;
    };
    if phase == PointerPhase::Press {
        s.hosted.typing = None;
    }
    let world = s.screen_to_world(screen);
    let event = PointerEvent {
        phase,
        button: Button::Left,
        world,
        screen,
        modifiers: Modifiers {
            shift,
            ctrl,
            alt: false,
        },
    };
    run(ui, s, index, |tool, cx| tool.pointer(cx, &event));
}

/// A key for the active tool; `true` if it used it.
pub fn key(ui: &MainWindow, s: &mut State, key: ToolKey) -> bool {
    let Some(index) = s.hosted.index(ui.get_tool()) else {
        return false;
    };
    run(ui, s, index, |tool, cx| tool.key(cx, key)) == Handled::Yes
}

/// Lets the active tool and the one editing the selection finish what is
/// open (typing, drags), e.g. before undo or a press of another tool.
pub fn settle(ui: &MainWindow, s: &mut State) {
    s.hosted.typing = None;
    let targets = [
        s.hosted.index(ui.get_tool()),
        panel_tool(ui, s).map(|(i, _)| i),
    ];
    for (n, index) in targets.into_iter().enumerate() {
        if let Some(i) = index
            && (n == 0 || targets[0] != Some(i))
        {
            run(ui, s, i, |tool, cx| tool.deactivate(cx));
        }
    }
}

/// The toolbar switched tools: deactivates the old one, activates the new one.
pub fn switched(ui: &MainWindow, s: &mut State) {
    s.hosted.typing = None;
    if let Some(old) = s.hosted.active.take() {
        run(ui, s, old, |tool, cx| tool.deactivate(cx));
    }
    let new = s.hosted.index(ui.get_tool());
    if let Some(i) = new {
        run(ui, s, i, |tool, cx| tool.activate(cx));
    }
    s.hosted.active = new;
    let hint = new.map_or("", |i| s.hosted.tools[i].hint());
    ui.set_plugin_hint(hint.into());
}

/// Options of every hosted tool, for the settings file.
pub fn settings(s: &State) -> BTreeMap<String, mapsloth_plugin_api::ToolSettings> {
    s.hosted
        .tools
        .iter()
        .map(|t| (t.id().to_string(), t.settings()))
        .filter(|(_, options)| !options.is_empty())
        .collect()
}

/// Takes over options from the settings file.
pub fn restore(s: &mut State, options: &BTreeMap<String, mapsloth_plugin_api::ToolSettings>) {
    for tool in &mut s.hosted.tools {
        if let Some(o) = options.get(tool.id()) {
            tool.restore(o);
        }
    }
}

fn widget_row(w: &Widget) -> PanelWidget {
    let strings = |v: &[String]| -> ModelRc<SharedString> {
        ModelRc::new(VecModel::from(
            v.iter()
                .map(|s| SharedString::from(s.as_str()))
                .collect::<Vec<_>>(),
        ))
    };
    let mut row = PanelWidget {
        kind: 0,
        id: SharedString::new(),
        label: SharedString::new(),
        text: SharedString::new(),
        placeholder: SharedString::new(),
        options: ModelRc::default(),
        selected: 0,
        min: 0.0,
        max: 1.0,
        value: 0.0,
        enabled: true,
        rows: ModelRc::default(),
    };
    match w {
        Widget::Caption(text) => row.label = text.into(),
        Widget::Hint(text) => {
            row.kind = 1;
            row.label = text.into();
        }
        Widget::Menu {
            id,
            options,
            selected,
        } => {
            row.kind = 2;
            row.id = id.into();
            row.options = strings(options);
            row.selected = *selected as i32;
        }
        Widget::Slider {
            id,
            label,
            min,
            max,
            value,
        } => {
            row.kind = 3;
            row.id = id.into();
            row.label = label.into();
            (row.min, row.max, row.value) = (*min as f32, *max as f32, *value as f32);
        }
        Widget::Button { id, label, enabled } => {
            row.kind = 4;
            row.id = id.into();
            row.label = label.into();
            row.enabled = *enabled;
        }
        Widget::TextField {
            id,
            label,
            value,
            placeholder,
            multiline,
        } => {
            row.kind = if *multiline { 6 } else { 5 };
            row.id = id.into();
            row.label = label.into();
            row.text = value.into();
            row.placeholder = placeholder.into();
        }
        Widget::List { id, rows, empty } => {
            row.kind = 7;
            row.id = id.into();
            row.placeholder = empty.into();
            row.rows = ModelRc::new(VecModel::from(
                rows.iter()
                    .map(|r| PanelItem {
                        key: r.key.as_str().into(),
                        label: r.label.as_str().into(),
                        selected: r.selected,
                    })
                    .collect::<Vec<_>>(),
            ));
        }
    }
    row
}

/// The id of a widget, if it has one.
fn widget_id(w: &Widget) -> Option<&str> {
    match w {
        Widget::Caption(_) | Widget::Hint(_) => None,
        Widget::Menu { id, .. }
        | Widget::Slider { id, .. }
        | Widget::Button { id, .. }
        | Widget::TextField { id, .. }
        | Widget::List { id, .. } => Some(id),
    }
}

/// Pushes the panel of the tool whose panel shows, changing only rows
/// that changed (so focus and cursors stay).
fn show_panel(ui: &MainWindow, s: &State) {
    let target = panel_tool(ui, s);
    let panel = target
        .and_then(|(i, _)| view(ui, s, i, |tool, view| tool.panel(view)))
        .unwrap_or_default();
    ui.set_tool_widgets_inspect(target.is_some_and(|(_, inspects)| inspects));
    let hosted = &s.hosted;
    let mut shown = hosted.shown.borrow_mut();
    let same_shape = shown.0 == target.map(|(i, _)| i)
        && shown.1.len() == panel.widgets.len()
        && shown.1.iter().zip(&panel.widgets).all(|(old, new)| {
            old.as_ref().is_none_or(|old| {
                std::mem::discriminant(old) == std::mem::discriminant(new)
                    && widget_id(old) == widget_id(new)
            })
        });
    if !same_shape {
        hosted
            .model
            .set_vec(panel.widgets.iter().map(widget_row).collect::<Vec<_>>());
        *shown = (
            target.map(|(i, _)| i),
            panel.widgets.into_iter().map(Some).collect(),
        );
    } else {
        for (row, new) in panel.widgets.into_iter().enumerate() {
            let typing = hosted
                .typing
                .as_deref()
                .is_some_and(|t| widget_id(&new) == Some(t));
            if shown.1[row].as_ref() != Some(&new) && !typing {
                hosted.model.set_row_data(row, widget_row(&new));
                shown.1[row] = Some(new);
            }
        }
    }
}

/// Path commands for `points` in screen coordinates.
fn line(view: &ToolView, points: &[Point], closed: bool, out: &mut String) {
    for (i, p) in points.iter().enumerate() {
        let q = view.to_screen(*p);
        let _ = write!(
            out,
            "{} {:.1} {:.1} ",
            if i == 0 { "M" } else { "L" },
            q.x,
            q.y
        );
    }
    if closed && points.len() > 2 {
        out.push_str("Z ");
    }
}

/// A circle of `r` screen pixels around screen point `c` (two arcs).
fn circle(c: Point, r: f64, out: &mut String) {
    let _ = write!(
        out,
        "M {:.1} {:.1} A {r:.1} {r:.1} 0 1 0 {:.1} {:.1} A {r:.1} {r:.1} 0 1 0 {:.1} {:.1} ",
        c.x - r,
        c.y,
        c.x + r,
        c.y,
        c.x - r,
        c.y
    );
}

/// The overlay's path commands by layer: draft, dots, next, highlight,
/// warning, notice.
fn overlay_paths(v: &ToolView, shapes: &[Shape]) -> [String; 6] {
    let mut out: [String; 6] = Default::default();
    let slot = |style: Style| match style {
        Style::Draft => 0,
        Style::Next => 2,
        Style::Highlight => 3,
        Style::Warning => 4,
        Style::Notice => 5,
    };
    for shape in shapes {
        match shape {
            Shape::Line {
                points,
                closed,
                style,
            } => line(v, points, *closed, &mut out[slot(*style)]),
            Shape::Dots { points, .. } => {
                for p in points {
                    circle(v.to_screen(*p), 4.0, &mut out[1]);
                }
            }
            Shape::Circle {
                center,
                radius,
                style,
            } => circle(
                v.to_screen(*center),
                radius * v.camera.zoom,
                &mut out[slot(*style)],
            ),
            Shape::Rect { rect, style } => line(
                v,
                &[
                    rect.min,
                    Point::new(rect.max.x, rect.min.y),
                    rect.max,
                    Point::new(rect.min.x, rect.max.y),
                ],
                true,
                &mut out[slot(*style)],
            ),
        }
    }
    out
}

/// Draws the active tool's overlay.
fn show_overlay(ui: &MainWindow, s: &State) {
    let paths = s
        .hosted
        .index(ui.get_tool())
        .and_then(|i| view(ui, s, i, |tool, v| overlay_paths(v, &tool.overlay(v))))
        .unwrap_or_default();
    let [draft, dots, next, highlight, warning, notice] = paths;
    ui.set_tool_draft(draft.into());
    ui.set_tool_dots(dots.into());
    ui.set_tool_next(next.into());
    ui.set_tool_highlight(highlight.into());
    ui.set_tool_warning(warning.into());
    ui.set_tool_notice(notice.into());
}

/// Pushes the hosted tools' panel and overlay into the window.
pub fn show(ui: &MainWindow, s: &State) {
    show_panel(ui, s);
    show_overlay(ui, s);
}

/// A panel change for the tool whose panel shows.
fn panel_event(ui: &MainWindow, s: &mut State, event: PanelEvent) {
    let Some((index, _)) = panel_tool(ui, s) else {
        return;
    };
    let id = match &event {
        PanelEvent::Menu { id, .. }
        | PanelEvent::Slider { id, .. }
        | PanelEvent::SliderDone { id }
        | PanelEvent::Button { id }
        | PanelEvent::Text { id, .. }
        | PanelEvent::TextDone { id, .. }
        | PanelEvent::ListPick { id, .. } => id.clone(),
    };
    s.hosted.typing = matches!(event, PanelEvent::Text { .. }).then(|| id.clone());
    run(ui, s, index, |tool, cx| tool.panel_event(cx, &event));
    if !matches!(event, PanelEvent::Text { .. }) {
        // The user may have left the control showing something the tool
        // didn't take (e.g. invalid text): show the tool's state again.
        let mut shown = s.hosted.shown.borrow_mut();
        for w in shown.1.iter_mut() {
            if w.as_ref().and_then(widget_id) == Some(id.as_str()) {
                *w = None;
            }
        }
    }
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    ui.set_tool_widgets(ModelRc::from(state.borrow().hosted.model.clone()));
    let menu = with_state(ui, state, |ui, s, (id, index): (SharedString, i32)| {
        let index = usize::try_from(index).unwrap_or(0);
        panel_event(
            ui,
            s,
            PanelEvent::Menu {
                id: id.into(),
                index,
            },
        );
    });
    ui.on_tool_menu(move |id, index| menu((id, index)));
    let slider = with_state(ui, state, |ui, s, (id, value): (SharedString, f32)| {
        let value = f64::from(value);
        panel_event(
            ui,
            s,
            PanelEvent::Slider {
                id: id.into(),
                value,
            },
        );
    });
    ui.on_tool_slider(move |id, value| slider((id, value)));
    ui.on_tool_slider_done(with_state(ui, state, |ui, s, id: SharedString| {
        panel_event(ui, s, PanelEvent::SliderDone { id: id.into() });
    }));
    ui.on_tool_button(with_state(ui, state, |ui, s, id: SharedString| {
        panel_event(ui, s, PanelEvent::Button { id: id.into() });
    }));
    let text = with_state(
        ui,
        state,
        |ui, s, (id, text): (SharedString, SharedString)| {
            panel_event(
                ui,
                s,
                PanelEvent::Text {
                    id: id.into(),
                    text: text.into(),
                },
            );
        },
    );
    ui.on_tool_text(move |id, t| text((id, t)));
    let done = with_state(
        ui,
        state,
        |ui, s, (id, text): (SharedString, SharedString)| {
            panel_event(
                ui,
                s,
                PanelEvent::TextDone {
                    id: id.into(),
                    text: text.into(),
                },
            );
        },
    );
    ui.on_tool_text_done(move |id, t| done((id, t)));
    let pick = with_state(ui, state, |ui, s, (id, index): (SharedString, i32)| {
        let index = usize::try_from(index).unwrap_or(0);
        panel_event(
            ui,
            s,
            PanelEvent::ListPick {
                id: id.into(),
                index,
            },
        );
    });
    ui.on_tool_list_pick(move |id, index| pick((id, index)));
}
