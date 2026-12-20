//! Hosts the tools on the plugin API (ADR-0036): routes pointer events,
//! keys and panel changes to them, and draws their overlays and panels.
//! Tools not moved yet are still handled by `input.rs`.

use std::{cell::RefCell, collections::BTreeMap, fmt::Write, rc::Rc, time::Instant};

use mapsloth_application::{
    camera::Camera,
    snap::{SnapMode, SnapSettings},
};
use mapsloth_domain::{
    color::Color,
    geometry::{Point, Rect},
    scene::ContentHash,
};
use mapsloth_plugin_api::{
    Button, Cursor, Drops, Handled, Modifiers, Panel, PanelEvent, Picture, PointerEvent,
    PointerPhase, SWATCH_COLUMNS, Shape, Style, Tool, ToolContext, ToolKey, ToolView, Widget,
};
use slint::{ComponentHandle, FilterModel, Model, ModelRc, SharedString, VecModel};

use crate::{
    MainWindow, Shared, State,
    assets::slint_image,
    generated::{
        PanelAsset, PanelCell, PanelItem, PanelWidget, ToolEntry, ToolGroup, ToolLabel, ToolRow,
    },
    sound, stamps, with_state,
};

/// How close (logical pixels) other objects' edges attract.
const SNAP_REACH: f64 = 10.0;

/// The tool Esc leads back to and new documents start with.
const SELECT: &str = "mapsloth.select";
/// The tool picking an asset switches to unless the active tool uses it.
pub const PLACE: &str = "mapsloth.place";

/// A panel widget (row) that takes dropped assets, and the entry on it.
type DropSpot = (usize, Option<usize>);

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
    /// Where each panel widget that takes dropped assets is (window
    /// coordinates), by row.
    /// Shared with the window's callback, which may run while the state
    /// is borrowed.
    drop_areas: Rc<RefCell<Vec<(usize, Rect)>>>,
    /// An asset dragged from the browser and the panel widget (row, entry)
    /// it is over.
    dragging: Option<(ContentHash, Option<DropSpot>)>,
    /// The document the tools last worked on.
    generation: u64,
    /// Images converted for the window, by picture (most recent last).
    pictures: RefCell<Vec<(Picture, slint::Image)>>,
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
            drop_areas: Rc::default(),
            dragging: None,
            generation: 0,
            pictures: RefCell::new(Vec::new()),
        }
    }

    fn index(&self, id: &str) -> Option<usize> {
        self.tools.iter().position(|t| t.id() == id)
    }
}

/// Snapping as set in the status bar, without Ctrl.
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
    // Another document: drafts of the old one are dropped first.
    let generation = s.session.document().generation();
    if s.hosted.generation != generation {
        s.hosted.generation = generation;
        for i in 0..s.hosted.tools.len() {
            with_context(ui, s, i, |tool, cx| tool.deactivate(cx));
        }
    }
    with_context(ui, s, index, f)
}

/// [`run`] without the document check.
fn with_context<R>(
    ui: &MainWindow,
    s: &mut State,
    index: usize,
    f: impl FnOnce(&mut dyn Tool, &mut ToolContext) -> R,
) -> R {
    // Before the first frame the view's size is unknown: tools get a
    // stand-in camera, and the first frame fits the map as usual.
    let fitted = s.camera.is_some();
    let mut view_camera = s.camera.unwrap_or_default();
    let snap = snap(ui, view_camera.zoom);
    let State {
        hosted,
        session,
        selection,
        camera,
        services,
        assets,
        selected_asset,
        color,
        status,
        map_size,
        door_preview,
        ..
    } = s;
    let target_layer = session.document().object_layer().ok();
    let mut preview = None;
    let mut sound = None;
    let mut cx = ToolContext {
        editor: session.document_mut().editor_mut(),
        selection,
        camera: &mut view_camera,
        ids: services.ids.as_mut(),
        view_size: *map_size,
        snap,
        assets: assets.as_ref(),
        picked_asset: selected_asset.as_ref(),
        color: *color,
        target_layer,
        status,
        preview_door: &mut preview,
        preview_sound: &mut sound,
    };
    let result = f(hosted.tools[index].as_mut(), &mut cx);
    if let Some(door) = preview {
        *door_preview = Some((door, Instant::now()));
    }
    if fitted || view_camera != Camera::default() {
        *camera = Some(view_camera);
    }
    if let Some(sound) = sound {
        sound::preview(ui, s, sound);
    }
    result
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
        scene: s.session.document().scene(),
        selection: &s.selection,
        camera,
        view_size: s.map_size,
        snap: snap(ui, camera.zoom),
        assets: s.assets.as_ref(),
        picked_asset: s.selected_asset.as_ref(),
        color: s.color,
        target_layer: s.session.document().object_layer().ok(),
    };
    Some(f(s.hosted.tools[index].as_ref(), &view))
}

/// The tool whose panel shows: the active one, or in the Select tool the
/// one that edits the selected element. `true` = it inspects.
fn panel_tool(ui: &MainWindow, s: &State) -> Option<(usize, bool)> {
    let active = s.hosted.index(&ui.get_tool())?;
    let own = view(ui, s, active, |tool, v| !tool.panel(v).is_empty()).unwrap_or(false);
    if own {
        return Some((active, false));
    }
    // A tool without a panel shows the panel of the tool that edits the
    // selected element (the Select tool with a door selected: the Door tool's).
    let element = s.selection.element()?;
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
    let Some(index) = s.hosted.index(&ui.get_tool()) else {
        return;
    };
    if phase == PointerPhase::Press {
        // The tool editing the selection finishes what is open (typing).
        if let Some((other, true)) = panel_tool(ui, s)
            && other != index
        {
            run(ui, s, other, |tool, cx| tool.deactivate(cx));
        }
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
    let Some(index) = s.hosted.index(&ui.get_tool()) else {
        return false;
    };
    run(ui, s, index, |tool, cx| tool.key(cx, key)) == Handled::Yes
}

/// Lets the active tool and the one editing the selection finish an open
/// edit (typing in a panel, a drag) before undo or panning. Drafts that
/// haven't changed the map yet (a portal entrance, wall points) stay.
pub fn settle(ui: &MainWindow, s: &mut State) {
    s.hosted.typing = None;
    if !s.session.document().editor().in_transaction() {
        return;
    }
    let targets = [
        s.hosted.index(&ui.get_tool()),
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

/// The user switched tools: deactivates the old one, activates the new one.
/// `false` if the tool was active already (switched early, e.g. by
/// [`prefab_picked`], before the window reported the change).
pub fn switched(ui: &MainWindow, s: &mut State) -> bool {
    let new = s.hosted.index(&ui.get_tool());
    if new.is_some() && new == s.hosted.active {
        return false;
    }
    s.hosted.typing = None;
    if let Some(old) = s.hosted.active.take() {
        run(ui, s, old, |tool, cx| tool.deactivate(cx));
    }
    if let Some(i) = new {
        run(ui, s, i, |tool, cx| tool.activate(cx));
    }
    s.hosted.active = new;
    let (hint, title) = new.map_or((String::new(), String::new()), |i| {
        let tool = &s.hosted.tools[i];
        let title = match tool.shortcut() {
            Some(key) => format!("{} ({})", tool.name(), key.to_uppercase()),
            None => tool.name().to_string(),
        };
        (tool.hint().to_string(), title)
    });
    ui.set_plugin_hint(hint.into());
    ui.set_plugin_title(title.into());
    // The library's "For this tool" follows the active tool.
    let category = new.map_or("", |i| s.hosted.tools[i].asset_category());
    ui.set_library_tool_category(category.into());
    s.grid.set_tool_category(category);
    let cursor = new.map_or(Cursor::Default, |i| s.hosted.tools[i].cursor());
    ui.set_tool_cursor(match cursor {
        Cursor::Default => 0,
        Cursor::Crosshair => 1,
        Cursor::Grab => 2,
    });
    keep_selection(s, new);
    true
}

/// The first tool that stamps prefabs.
fn prefab_tool(s: &State) -> Option<usize> {
    s.hosted.tools.iter().position(|t| t.takes_prefabs())
}

/// Switches to the tool that stamps prefabs (unless it is active) and
/// returns it; `None` if there is none.
pub fn open_prefab_tool(ui: &MainWindow, s: &mut State) -> Option<usize> {
    if let Some(i) = s.hosted.index(&ui.get_tool())
        && s.hosted.tools[i].takes_prefabs()
    {
        return Some(i);
    }
    let i = prefab_tool(s)?;
    ui.set_tool(s.hosted.tools[i].id().into());
    switched(ui, s);
    Some(i)
}

/// A stamp was picked in the library: the tool that stamps prefabs gets
/// it (switched to first). `false` if there is none.
pub fn prefab_picked(ui: &MainWindow, s: &mut State, key: &str) -> bool {
    let Some(index) = open_prefab_tool(ui, s) else {
        return false;
    };
    run(ui, s, index, |tool, cx| tool.prefab_picked(cx, key));
    true
}

/// After switching to tool `index`: what was selected only stays where the
/// tool works on it (objects for Select and Stamp, a wall for Wall, …).
fn keep_selection(s: &mut State, index: Option<usize>) {
    let tool = index.map(|i| s.hosted.tools[i].as_ref());
    let keep_objects = tool.is_some_and(|t| t.keeps_objects());
    let keep_element = s
        .selection
        .element()
        .is_some_and(|e| tool.is_some_and(|t| t.keeps(e)));
    if !keep_objects {
        s.selection.clear();
    }
    if !keep_element {
        s.selection.clear_element();
    }
}

/// Esc with nothing to cancel: back to the Select tool. Returns `false` if
/// it is active already.
pub fn leave(ui: &MainWindow) -> bool {
    if ui.get_tool() == SELECT {
        return false;
    }
    ui.set_tool(SELECT.into());
    true
}

/// Every tool's id, name and key (for the command palette).
pub fn tool_list(s: &State) -> Vec<(String, String, String)> {
    s.hosted
        .tools
        .iter()
        .map(|t| {
            let key = t
                .shortcut()
                .map(|k| k.to_uppercase().to_string())
                .unwrap_or_default();
            (t.id().to_string(), t.name().to_string(), key)
        })
        .collect()
}

/// Whether the Select tool is active.
pub fn in_select(ui: &MainWindow) -> bool {
    ui.get_tool() == SELECT
}

/// The active tool's name, e.g. `Wall`.
pub fn tool_name(ui: &MainWindow, s: &State) -> String {
    s.hosted
        .index(&ui.get_tool())
        .map_or_else(String::new, |i| s.hosted.tools[i].name().to_string())
}

/// What picking a palette colour does now, for the line under the palette.
pub fn palette_hint(ui: &MainWindow, s: &State) -> String {
    let own = s
        .hosted
        .index(&ui.get_tool())
        .and_then(|i| view(ui, s, i, |tool, v| tool.color_target(v)).flatten());
    if let Some(text) = own {
        return text;
    }
    if s.selection.light().is_some() {
        return "A colour recolours the selected light".into();
    }
    match s.selection.ids().len() {
        0 => "A colour is for new objects".into(),
        1 => "A colour recolours the selected object and new ones".into(),
        n => format!("A colour recolours the {n} selected objects and new ones"),
    }
}

/// Whether the active tool's pointer is a brush.
pub fn is_brush(ui: &MainWindow, s: &State) -> bool {
    s.hosted
        .index(&ui.get_tool())
        .is_some_and(|i| s.hosted.tools[i].is_brush())
}

/// A palette colour was picked: `true` if the active tool used it.
pub fn color_picked(ui: &MainWindow, s: &mut State, color: Option<Color>) -> bool {
    let Some(index) = s.hosted.index(&ui.get_tool()) else {
        return false;
    };
    run(ui, s, index, |tool, cx| tool.color_picked(cx, color)) == Handled::Yes
}

/// An asset was picked in the browser: `true` if the active tool works
/// with it (else the host switches to placing it).
/// Tools whose panel takes assets dropped from the browser keep going too:
/// the picked asset is what the user drags there.
pub fn asset_picked(ui: &MainWindow, s: &mut State, asset: &ContentHash) -> bool {
    let Some(index) = s.hosted.index(&ui.get_tool()) else {
        return false;
    };
    if run(ui, s, index, |tool, cx| tool.asset_picked(cx, asset)) == Handled::Yes {
        return true;
    }
    view(ui, s, index, |tool, v| {
        tool.panel(v)
            .widgets
            .iter()
            .any(|w| drops(w) != Drops::None)
    })
    .unwrap_or(false)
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

/// `picture` as a window image, converted once while it stays in use.
fn image(s: &State, picture: &Picture) -> slint::Image {
    let mut cache = s.hosted.pictures.borrow_mut();
    if let Some((_, image)) = cache.iter().find(|(p, _)| p == picture) {
        return image.clone();
    }
    let image = slint_image(&picture.0);
    cache.push((picture.clone(), image.clone()));
    // The panel preview and the overlay share pictures; keep a few.
    if cache.len() > 4 {
        cache.remove(0);
    }
    image
}

/// `color` for the window (transparent for none).
fn dot(color: Option<Color>) -> slint::Color {
    color.map_or_else(Default::default, |c| {
        slint::Color::from_argb_u8(c.a, c.r, c.g, c.b)
    })
}

/// What panel rows show besides the widget itself: asset thumbnails and
/// names, and pictures as window images (the state; fakes in tests).
trait RowImages {
    /// The asset's thumbnail, and whether it was ready (else a placeholder).
    fn thumbnail(&self, hash: &ContentHash) -> (slint::Image, bool);
    /// The asset's name.
    fn name(&self, hash: &ContentHash) -> String;
    /// `picture` as a window image.
    fn picture(&self, picture: &Picture) -> slint::Image;
}

impl RowImages for State {
    fn thumbnail(&self, hash: &ContentHash) -> (slint::Image, bool) {
        self.assets.thumbnail(hash)
    }

    fn name(&self, hash: &ContentHash) -> String {
        self.assets.name(hash)
    }

    fn picture(&self, picture: &Picture) -> slint::Image {
        image(self, picture)
    }
}

/// The panel row for `w`, and whether all its thumbnails were ready.
fn widget_row(s: &impl RowImages, w: &Widget) -> (PanelWidget, bool) {
    let strings = |v: &[String]| -> ModelRc<SharedString> {
        ModelRc::new(VecModel::from(
            v.iter()
                .map(|s| SharedString::from(s.as_str()))
                .collect::<Vec<_>>(),
        ))
    };
    let mut row = PanelWidget {
        inspector: false,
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
        cells: ModelRc::default(),
        assets: ModelRc::default(),
        removable: false,
        drop_hover: -2,
        drop_ready: false,
        footer: false,
        picture: Default::default(),
        rotation: 0.0,
    };
    let mut ready = true;
    match w {
        // Sliders side by side (other rows are unpacked, `unpack_rows`).
        Widget::Row(widgets) => {
            row.kind = 13;
            let cells: Vec<PanelCell> = widgets
                .iter()
                .filter_map(|w| match w {
                    Widget::Slider {
                        id,
                        label,
                        min,
                        max,
                        value,
                    } => Some(PanelCell {
                        id: id.into(),
                        label: label.into(),
                        min: *min as f32,
                        max: *max as f32,
                        value: *value as f32,
                    }),
                    _ => None,
                })
                .collect();
            row.cells = ModelRc::new(VecModel::from(cells));
        }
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
        Widget::Number {
            id,
            label,
            min,
            max,
            value,
            scale,
            unit,
            ..
        } => {
            row.kind = 10;
            row.id = id.into();
            row.label = label.into();
            row.text = number(*value * *scale).into();
            row.placeholder = unit.into();
            (row.min, row.max) = (*min as f32, *max as f32);
            row.value = value.clamp(*min, *max) as f32;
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
        Widget::Assets {
            id,
            items,
            empty,
            removable,
            ..
        } => {
            row.kind = 8;
            row.id = id.into();
            row.placeholder = empty.into();
            row.removable = *removable;
            row.assets = asset_entries(s, items, &mut ready);
        }
        Widget::Swatches {
            id,
            items,
            removable,
            ..
        } => {
            row.kind = 12;
            row.id = id.into();
            row.removable = *removable;
            row.assets = asset_entries(s, items, &mut ready);
        }
        Widget::Choice {
            id,
            label,
            options,
            selected,
        } => {
            row.kind = 11;
            row.id = id.into();
            row.label = label.into();
            row.options = strings(options);
            row.selected = *selected as i32;
        }
        Widget::Image { picture, rotation } => {
            row.kind = 9;
            row.picture = s.picture(picture);
            row.rotation = *rotation as f32;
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
    (row, ready)
}

/// The entries of an assets or swatches widget; `ready` turns false while
/// a thumbnail decodes.
fn asset_entries(
    s: &impl RowImages,
    items: &[mapsloth_plugin_api::AssetItem],
    ready: &mut bool,
) -> ModelRc<PanelAsset> {
    let assets: Vec<PanelAsset> = items
        .iter()
        .map(|item| match &item.asset {
            Some(hash) => {
                let (image, done) = s.thumbnail(hash);
                *ready &= done;
                PanelAsset {
                    image,
                    name: s.name(hash).into(),
                    caption: item.caption.as_str().into(),
                    filled: true,
                    selected: item.selected,
                    has_dot: item.color.is_some(),
                    dot: dot(item.color),
                    adds: item.adds,
                }
            }
            None => PanelAsset {
                image: Default::default(),
                name: item.empty.as_str().into(),
                caption: item.caption.as_str().into(),
                filled: false,
                selected: item.selected,
                has_dot: item.color.is_some(),
                dot: dot(item.color),
                adds: item.adds,
            },
        })
        .collect();
    ModelRc::new(VecModel::from(assets))
}

/// `v` with at most two decimals and none needless (`2.5`, `40`).
fn number(v: f64) -> String {
    let rounded = (v * 100.0).round() / 100.0;
    format!("{}", rounded + 0.0)
}

/// A value typed into number widget `id`: `Some(value)` in the tool's
/// unit, within the widget's range, if `text` is a number.
fn typed_number(s: &State, id: &str, text: &str) -> Option<f64> {
    typed_value(s.hosted.shown.borrow().1.iter().flatten(), id, text)
}

/// A value typed into number widget `id` among `widgets`: `Some(value)` in
/// the tool's unit (the shown value divided by the widget's scale), at
/// least its minimum and at most its limit, if `text` is a number (a
/// decimal comma works too).
fn typed_value<'a>(
    widgets: impl IntoIterator<Item = &'a Widget>,
    id: &str,
    text: &str,
) -> Option<f64> {
    let typed = text.trim().replace(',', ".").parse::<f64>().ok()?;
    widgets.into_iter().find_map(|w| match w {
        Widget::Number {
            id: wid,
            min,
            limit,
            scale,
            ..
        } if wid == id && typed.is_finite() => {
            let value = typed / scale.abs().max(f64::EPSILON);
            Some(value.clamp(*min, limit.max(*min)))
        }
        _ => None,
    })
}

/// Where widget `w` takes assets dropped from the browser.
fn drops(w: &Widget) -> Drops {
    match w {
        Widget::Assets { drops, .. } | Widget::Swatches { drops, .. } => *drops,
        _ => Drops::None,
    }
}

/// The id of a widget, if it has one.
fn widget_id(w: &Widget) -> Option<&str> {
    match w {
        Widget::Caption(_) | Widget::Hint(_) | Widget::Image { .. } | Widget::Row(_) => None,
        Widget::Menu { id, .. }
        | Widget::Slider { id, .. }
        | Widget::Number { id, .. }
        | Widget::Button { id, .. }
        | Widget::TextField { id, .. }
        | Widget::Assets { id, .. }
        | Widget::Swatches { id, .. }
        | Widget::Choice { id, .. }
        | Widget::List { id, .. } => Some(id),
    }
}

/// Updates a shown row of sliders (`old`) in place for `new`, so a slider
/// being dragged stays (a new cell model would make new sliders and end
/// the drag).
fn keep_cells(old: Option<PanelWidget>, new: &mut PanelWidget) {
    let Some(old) = old.filter(|o| o.kind == 13 && new.kind == 13) else {
        return;
    };
    if old.cells.row_count() != new.cells.row_count() {
        return;
    }
    for i in 0..new.cells.row_count() {
        if let Some(cell) = new.cells.row_data(i)
            && old.cells.row_data(i).as_ref() != Some(&cell)
        {
            old.cells.set_row_data(i, cell);
        }
    }
    new.cells = old.cells;
}

/// `panel` with the rows this UI can't put side by side (all but rows of
/// sliders) unpacked into their widgets, one below the other; the sections
/// still start at the same widgets.
fn unpack_rows(panel: Panel) -> Panel {
    let sliders = |ws: &[Widget]| ws.iter().all(|w| matches!(w, Widget::Slider { .. }));
    let mut widgets = Vec::with_capacity(panel.widgets.len());
    // Where each widget (and the end) went.
    let mut moved = Vec::with_capacity(panel.widgets.len() + 1);
    for w in panel.widgets {
        moved.push(widgets.len());
        match w {
            Widget::Row(ws) if !sliders(&ws) => widgets.extend(ws),
            w => widgets.push(w),
        }
    }
    moved.push(widgets.len());
    let at = |i: usize| moved[i.min(moved.len() - 1)];
    Panel {
        widgets,
        selected_from: panel.selected_from.map(at),
        footer_from: panel.footer_from.map(at),
    }
}

/// Pushes the panel of the tool whose panel shows, changing only rows
/// that changed (so focus and cursors stay).
fn show_panel(ui: &MainWindow, s: &State) {
    let target = panel_tool(ui, s);
    // The Select tool shows only the part editing the selected element.
    let panel = target
        .and_then(|(i, inspects)| {
            view(ui, s, i, |tool, view| {
                let panel = tool.panel(view);
                if inspects { panel.inspected() } else { panel }
            })
        })
        .map(unpack_rows)
        .unwrap_or_default();
    // Rows from here on are the "Selected …" part: the inspector shows them,
    // the tools dock the rest (ADR-0059). An inspected panel is all selected.
    let split = if target.is_some_and(|(_, inspects)| inspects) {
        0
    } else {
        panel.selected_from.unwrap_or(panel.widgets.len())
    };
    // Rows from `footer` to `split` stay at the bottom of the tools dock.
    let footer = panel.footer_from.unwrap_or(split).min(split);
    ui.set_tool_widgets_inspect(target.is_some_and(|(_, inspects)| inspects));
    let hosted = &s.hosted;
    let mut shown = hosted.shown.borrow_mut();
    let same_shape = shown.0 == target.map(|(i, _)| i)
        && shown.1.len() == panel.widgets.len()
        && (0..shown.1.len()).all(|row| {
            hosted.model.row_data(row).is_some_and(|d| {
                d.inspector == (row >= split) && d.footer == (footer..split).contains(&row)
            })
        })
        && shown.1.iter().zip(&panel.widgets).all(|(old, new)| {
            old.as_ref().is_none_or(|old| {
                std::mem::discriminant(old) == std::mem::discriminant(new)
                    && widget_id(old) == widget_id(new)
            })
        });
    // Pushes widget `row`; it stays due (`None`) while thumbnails decode.
    let hover = hosted.dragging.as_ref().and_then(|(_, over)| *over);
    let push = |row: usize, w: &Widget| {
        let (mut data, ready) = widget_row(s, w);
        data.inspector = row >= split;
        data.footer = (footer..split).contains(&row);
        data.drop_ready = hosted.dragging.is_some() && drops(w) != Drops::None;
        if let Some((r, entry)) = hover
            && r == row
        {
            data.drop_hover = entry.map_or(-1, |e| e as i32);
        }
        (data, (ready && hover.is_none()).then(|| w.clone()))
    };
    if !same_shape {
        let (rows, kept): (Vec<_>, Vec<_>) = panel
            .widgets
            .iter()
            .enumerate()
            .map(|(row, w)| push(row, w))
            .unzip();
        // New rows report where they are once they exist. Slint reuses the
        // rows' elements, so a row that neither appears nor moves reports
        // nothing: its area stays, only rows no longer taking drops go.
        hosted.drop_areas.borrow_mut().retain(|(row, _)| {
            panel
                .widgets
                .get(*row)
                .is_some_and(|w| drops(w) != Drops::None)
        });
        hosted.model.set_vec(rows);
        *shown = (target.map(|(i, _)| i), kept);
    } else {
        for (row, new) in panel.widgets.iter().enumerate() {
            let typing = hosted
                .typing
                .as_deref()
                .is_some_and(|t| widget_id(new) == Some(t));
            if typing {
                // The field shows what is typed (two-way binding); remember
                // what the tool made of it, so later changes (undo) show.
                shown.1[row] = Some(new.clone());
            } else if shown.1[row].as_ref() != Some(new) {
                let (mut data, kept) = push(row, new);
                keep_cells(hosted.model.row_data(row), &mut data);
                hosted.model.set_row_data(row, data);
                shown.1[row] = kept;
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
/// warning, notice, brush, selection, guides, brush edge.
fn overlay_paths(v: &ToolView, shapes: &[Shape]) -> [String; 10] {
    let mut out: [String; 10] = Default::default();
    let slot = |style: Style| match style {
        Style::Draft => 0,
        Style::Next => 2,
        Style::Highlight => 3,
        Style::Warning => 4,
        Style::Notice => 5,
        Style::Brush => 6,
        Style::Selection => 7,
        Style::BrushEdge => 9,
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
            Shape::Image { .. } | Shape::Handles { .. } | Shape::Label { .. } => {}
            Shape::Guide { vertical, at } => {
                let q = v.to_screen(Point::new(*at, *at));
                let (w, h) = (v.view_size.x, v.view_size.y);
                let _ = if *vertical {
                    write!(out[8], "M {:.1} 0 L {:.1} {h:.1} ", q.x, q.x)
                } else {
                    write!(out[8], "M 0 {:.1} L {w:.1} {:.1} ", q.y, q.y)
                };
            }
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
    let drawn = s.hosted.index(&ui.get_tool()).and_then(|i| {
        view(ui, s, i, |tool, v| {
            let shapes = tool.overlay(v);
            // The first image of the overlay, at its place on the screen.
            let picture = shapes.iter().find_map(|shape| match shape {
                Shape::Image {
                    picture,
                    at,
                    origin,
                    size,
                    rotation,
                } => Some((picture.clone(), v.to_screen(*at), *origin, *size, *rotation)),
                _ => None,
            });
            let handles = shapes.iter().find_map(|shape| match shape {
                Shape::Handles { rect } => {
                    Some(Rect::spanning(v.to_screen(rect.min), v.to_screen(rect.max)))
                }
                _ => None,
            });
            let labels: Vec<ToolLabel> = shapes
                .iter()
                .filter_map(|shape| match shape {
                    Shape::Label { at, text } => {
                        let p = v.to_screen(*at);
                        Some(ToolLabel {
                            x: p.x as f32,
                            y: p.y as f32,
                            text: text.as_str().into(),
                        })
                    }
                    _ => None,
                })
                .collect();
            (
                overlay_paths(v, &shapes),
                picture,
                v.camera.zoom,
                handles,
                labels,
            )
        })
    });
    let (paths, picture, zoom, handles, labels) = drawn.unwrap_or_default();
    ui.set_tool_labels(ModelRc::new(VecModel::from(labels)));
    ui.set_handles_visible(handles.is_some());
    if let Some(h) = handles {
        ui.set_handles_x(h.min.x as f32);
        ui.set_handles_y(h.min.y as f32);
        ui.set_handles_width((h.max.x - h.min.x) as f32);
        ui.set_handles_height((h.max.y - h.min.y) as f32);
    }
    ui.set_tool_image_visible(picture.is_some());
    if let Some((picture, at, origin, size, rotation)) = picture {
        ui.set_tool_image(image(s, &picture));
        ui.set_tool_image_x(at.x as f32);
        ui.set_tool_image_y(at.y as f32);
        ui.set_tool_image_origin_x(origin.x as f32);
        ui.set_tool_image_origin_y(origin.y as f32);
        ui.set_tool_image_width(size.x as f32);
        ui.set_tool_image_height(size.y as f32);
        ui.set_tool_image_turn(rotation as f32);
        ui.set_tool_image_cell_pixels(zoom as f32);
    }
    let [
        draft,
        dots,
        next,
        highlight,
        warning,
        notice,
        brush,
        selection,
        guides,
        brush_edge,
    ] = paths;
    ui.set_tool_brush_edge(brush_edge.into());
    ui.set_tool_selection(selection.into());
    ui.set_tool_guides(guides.into());
    ui.set_tool_brush(brush.into());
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
        | PanelEvent::Remove { id, .. }
        | PanelEvent::Drop { id, .. }
        | PanelEvent::ListPick { id, .. } => id.clone(),
    };
    s.hosted.typing = matches!(event, PanelEvent::Text { .. }).then(|| id.clone());
    run(ui, s, index, |tool, cx| tool.panel_event(cx, &event));
    if !matches!(event, PanelEvent::Text { .. }) {
        // A stamp may have been saved (Select), renamed or deleted (Stamp):
        // only buttons and fields do that, not slider drags.
        if matches!(
            event,
            PanelEvent::Button { .. } | PanelEvent::TextDone { .. } | PanelEvent::Remove { .. }
        ) {
            stamps::refresh_if_shown(ui, s);
        }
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

/// The panel widget (row, entry) under window point `p` that takes
/// dropped assets.
fn drop_target(ui: &MainWindow, s: &State, p: Point) -> Option<DropSpot> {
    if !ui.get_tool_panel_open() {
        return None;
    }
    let (row, rect) = s
        .hosted
        .drop_areas
        .borrow()
        .iter()
        .copied()
        .find(|(_, r)| r.contains(p))?;
    let panel = panel_tool(ui, s).and_then(|(i, _)| view(ui, s, i, |tool, v| tool.panel(v)))?;
    drop_spot(panel.widgets.get(row)?, row, rect, p)
}

/// Where an asset let go at window point `p` lands on widget `w`, shown
/// as panel row `row` in `rect`: the row and the entry under `p` for
/// widgets taking drops on entries, the row alone for whole widgets.
fn drop_spot(w: &Widget, row: usize, rect: Rect, p: Point) -> Option<DropSpot> {
    // Entries are 48 px high, 4 px apart, inside 4 px of padding.
    let entry = |count: usize| {
        let i = ((p.y - rect.min.y - 4.0) / 52.0).floor();
        (i >= 0.0 && (i as usize) < count).then_some(i as usize)
    };
    match w {
        Widget::Assets {
            items,
            drops: Drops::Items,
            ..
        } => entry(items.len()).map(|e| (row, Some(e))),
        Widget::Assets {
            drops: Drops::Widget,
            ..
        }
        | Widget::Swatches {
            drops: Drops::Widget,
            ..
        } => Some((row, None)),
        // Tiles in rows of SWATCH_COLUMNS, as wide as the widget allows.
        Widget::Swatches {
            items,
            drops: Drops::Items,
            ..
        } => {
            let rows = items.len().div_ceil(SWATCH_COLUMNS).max(1);
            let col = ((p.x - rect.min.x) / (rect.max.x - rect.min.x).max(1.0)
                * SWATCH_COLUMNS as f64)
                .floor();
            let line =
                ((p.y - rect.min.y) / (rect.max.y - rect.min.y).max(1.0) * rows as f64).floor();
            let i = line * SWATCH_COLUMNS as f64 + col;
            (col >= 0.0 && line >= 0.0 && (i as usize) < items.len())
                .then_some((row, Some(i as usize)))
        }
        _ => None,
    }
}

/// An asset from the browser is dragged at window point `p`: marks the
/// panel widget it would land on.
pub fn drag_over(ui: &MainWindow, s: &mut State, asset: &ContentHash, p: Point) {
    let over = drop_target(ui, s, p);
    let started = s.hosted.dragging.is_none();
    let before = s.hosted.dragging.as_ref().and_then(|(_, o)| *o);
    s.hosted.dragging = Some((asset.clone(), over));
    if started {
        // Every widget that takes the asset shows it while it is dragged.
        redraw_rows(s);
    } else if before != over {
        let mut shown = s.hosted.shown.borrow_mut();
        for row in [before, over].into_iter().flatten().map(|(r, _)| r) {
            if let Some(w) = shown.1.get_mut(row) {
                *w = None;
            }
        }
    }
}

/// Pushes every panel row again on the next refresh.
fn redraw_rows(s: &State) {
    s.hosted.shown.borrow_mut().1.fill(None);
}

/// The dragged asset was let go: a panel widget under it gets it.
/// Returns whether one did.
pub fn dropped(ui: &MainWindow, s: &mut State) -> bool {
    let Some((asset, over)) = s.hosted.dragging.take() else {
        return false;
    };
    // The drop targets go back to normal.
    redraw_rows(s);
    let Some((row, index)) = over else {
        return false;
    };
    let panel = panel_tool(ui, s)
        .and_then(|(i, _)| view(ui, s, i, |tool, v| tool.panel(v)))
        .unwrap_or_default();
    let Some(id) = panel
        .widgets
        .get(row)
        .and_then(widget_id)
        .map(str::to_string)
    else {
        return false;
    };
    panel_event(ui, s, PanelEvent::Drop { id, index, asset });
    true
}

pub fn connect(ui: &MainWindow, state: &Shared) {
    connect_tools(ui, state);
    connect_input(ui, state);
    connect_panel(ui, state);
}

/// Tools in a row of the tools dock.
const TOOLS_PER_ROW: usize = 4;

/// The tools by group (in order), each group in rows, for the tools dock.
fn tool_groups(tools: &[Box<dyn Tool>], entries: &[ToolEntry]) -> Vec<ToolGroup> {
    let mut groups: Vec<(String, Vec<ToolEntry>)> = Vec::new();
    for (tool, entry) in tools.iter().zip(entries) {
        match groups.last_mut() {
            Some((g, list)) if g == tool.group() => list.push(entry.clone()),
            _ => groups.push((tool.group().to_string(), vec![entry.clone()])),
        }
    }
    groups
        .into_iter()
        .map(|(group, list)| ToolGroup {
            name: group_title(&group).into(),
            rows: ModelRc::new(VecModel::from(
                list.chunks(TOOLS_PER_ROW)
                    .map(|row| ToolRow {
                        tools: ModelRc::new(VecModel::from(row.to_vec())),
                    })
                    .collect::<Vec<_>>(),
            )),
        })
        .collect()
}

/// A group's title in the tools dock.
fn group_title(group: &str) -> String {
    match group {
        "notes" => "LIGHT AND NOTES".into(),
        "" => "MORE".into(),
        other => other.to_uppercase(),
    }
}

/// The tools column, the tools dock and the tools' shortcuts.
fn connect_tools(ui: &MainWindow, state: &Shared) {
    {
        let s = state.borrow();
        let tools = &s.hosted.tools;
        let buttons: Vec<ToolEntry> = tools
            .iter()
            .enumerate()
            .map(|(i, t)| ToolEntry {
                id: t.id().into(),
                name: t.name().into(),
                key: t
                    .shortcut()
                    .map(|key| key.to_uppercase().to_string())
                    .unwrap_or_default()
                    .into(),
                icon: t.icon().into(),
                letter: t
                    .name()
                    .chars()
                    .next()
                    .map(|c| c.to_uppercase().to_string())
                    .unwrap_or_default()
                    .into(),
                // A gap before the first tool of each group.
                gap: i > 0 && tools[i - 1].group() != t.group(),
            })
            .collect();
        ui.set_tool_groups(ModelRc::new(VecModel::from(tool_groups(tools, &buttons))));
        ui.set_tool_buttons(ModelRc::new(VecModel::from(buttons)));
    }
    ui.set_tool(SELECT.into());
    let shortcut = {
        let (weak, state) = (ui.as_weak(), state.clone());
        move |text: SharedString| {
            let (Some(ui), Some(c)) = (weak.upgrade(), text.chars().next()) else {
                return false;
            };
            let s = state.borrow();
            let Some(tool) = s.hosted.tools.iter().find(|t| t.shortcut() == Some(c)) else {
                return false;
            };
            ui.set_tool(tool.id().into());
            true
        }
    };
    ui.on_tool_shortcut(shortcut);
}

/// Drops, keys and the wheel over the map, for the active tool.
fn connect_input(ui: &MainWindow, state: &Shared) {
    let area = {
        let areas = state.borrow().hosted.drop_areas.clone();
        move |row: i32, x: f32, y: f32, w: f32, h: f32| {
            let Ok(row) = usize::try_from(row) else {
                return;
            };
            let rect = Rect::spanning(
                Point::new(f64::from(x), f64::from(y)),
                Point::new(f64::from(x + w), f64::from(y + h)),
            );
            let mut areas = areas.borrow_mut();
            areas.retain(|(r, _)| *r != row);
            areas.push((row, rect));
        }
    };
    ui.on_tool_drop_area(area);
    let key = {
        let (weak, state) = (ui.as_weak(), state.clone());
        move |text: SharedString| {
            let (Some(ui), Some(c)) = (weak.upgrade(), text.chars().next()) else {
                return false;
            };
            let mut s = state.borrow_mut();
            let used = self::key(&ui, &mut s, ToolKey::Char(c));
            crate::refresh(&ui, &s);
            used
        }
    };
    ui.on_tool_key(key);
    let wheel = {
        let (weak, state) = (ui.as_weak(), state.clone());
        move |delta: f32, shift: bool, alt: bool| {
            let Some(ui) = weak.upgrade() else {
                return false;
            };
            let mut s = state.borrow_mut();
            let Some(index) = s.hosted.index(&ui.get_tool()) else {
                return false;
            };
            let modifiers = Modifiers {
                shift,
                ctrl: false,
                alt,
            };
            let delta = f64::from(delta);
            let used = run(&ui, &mut s, index, |tool, cx| {
                tool.wheel(cx, delta, modifiers)
            });
            crate::refresh(&ui, &s);
            used == Handled::Yes
        }
    };
    ui.on_tool_wheel(wheel);
}

/// The tool panel's widgets: lists, menus, sliders, buttons, text fields.
fn connect_panel(ui: &MainWindow, state: &Shared) {
    let remove = with_state(ui, state, |ui, s, (id, index): (SharedString, i32)| {
        let index = usize::try_from(index).unwrap_or(0);
        panel_event(
            ui,
            s,
            PanelEvent::Remove {
                id: id.into(),
                index,
            },
        );
    });
    ui.on_tool_remove(move |id, index| remove((id, index)));
    let model = state.borrow().hosted.model.clone();
    ui.set_tool_widgets(ModelRc::from(model.clone()));
    // The tools dock shows the settings for new things, the inspector the
    // "Selected …" part (rows keep their order, so the inspector's rows
    // start at the dock's count).
    ui.set_tool_widgets_new(ModelRc::new(FilterModel::new(
        model.clone(),
        |w: &PanelWidget| !w.inspector && !w.footer,
    )));
    ui.set_tool_widgets_footer(ModelRc::new(FilterModel::new(
        model.clone(),
        |w: &PanelWidget| w.footer,
    )));
    ui.set_tool_widgets_selected(ModelRc::new(FilterModel::new(model, |w: &PanelWidget| {
        w.inspector
    })));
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
    let typed = with_state(
        ui,
        state,
        |ui, s, (id, text): (SharedString, SharedString)| {
            let id = id.to_string();
            match typed_number(s, &id, &text) {
                Some(value) => {
                    panel_event(
                        ui,
                        s,
                        PanelEvent::Slider {
                            id: id.clone(),
                            value,
                        },
                    );
                    panel_event(ui, s, PanelEvent::SliderDone { id });
                }
                None => {
                    s.status = "Enter a number".into();
                    // Show the tool's value again.
                    for w in s.hosted.shown.borrow_mut().1.iter_mut() {
                        if w.as_ref().and_then(widget_id) == Some(id.as_str()) {
                            *w = None;
                        }
                    }
                }
            }
        },
    );
    ui.on_tool_number(move |id, t| typed((id, t)));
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

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use mapsloth_application::{
        ports::{DecodedImage, NoAssets},
        selection::Selection,
    };
    use mapsloth_domain::{
        geometry::Rect,
        id::SceneId,
        scene::{Grid, Scene},
    };
    use mapsloth_plugin_api::{AssetItem, ListRow};

    use super::*;

    /// A 200 × 100 px view, 10 px per cell, centred on (10, 5): world
    /// (x, y) is screen (10x, 10y).
    fn paths(shapes: &[Shape]) -> [String; 10] {
        let scene = Scene::new(
            SceneId(1),
            "t",
            Grid::default(),
            Point::new(20.0, 10.0),
            vec![],
        );
        let selection = Selection::default();
        let view = ToolView {
            scene: &scene,
            selection: &selection,
            camera: Camera {
                center: Point::new(10.0, 5.0),
                zoom: 10.0,
            },
            view_size: Point::new(200.0, 100.0),
            snap: SnapSettings::default(),
            assets: &NoAssets,
            picked_asset: None,
            color: None,
            target_layer: None,
        };
        overlay_paths(&view, shapes)
    }

    #[test]
    fn lines_and_rects_become_screen_paths_on_their_style_layer() {
        let out = paths(&[
            Shape::Line {
                points: vec![Point::new(1.0, 1.0), Point::new(3.0, 1.0)],
                closed: true,
                style: Style::Draft,
            },
            Shape::Rect {
                rect: Rect {
                    min: Point::new(1.0, 2.0),
                    max: Point::new(2.0, 3.0),
                },
                style: Style::Warning,
            },
        ]);
        assert_eq!(out[0], "M 10.0 10.0 L 30.0 10.0 ", "two points never close");
        assert_eq!(out[4], "M 10.0 20.0 L 20.0 20.0 L 20.0 30.0 L 10.0 30.0 Z ");
        assert!(
            out.iter()
                .enumerate()
                .all(|(i, p)| i == 0 || i == 4 || p.is_empty()),
            "{out:?}"
        );
    }

    #[test]
    fn circles_scale_with_zoom_but_dots_do_not() {
        let out = paths(&[
            Shape::Circle {
                center: Point::new(5.0, 5.0),
                radius: 2.0,
                style: Style::Brush,
            },
            Shape::Dots {
                points: vec![Point::new(5.0, 5.0)],
                style: Style::Draft,
            },
        ]);
        assert_eq!(
            out[6], "M 30.0 50.0 A 20.0 20.0 0 1 0 70.0 50.0 A 20.0 20.0 0 1 0 30.0 50.0 ",
            "2 cells at 10 px per cell"
        );
        assert_eq!(
            out[1], "M 46.0 50.0 A 4.0 4.0 0 1 0 54.0 50.0 A 4.0 4.0 0 1 0 46.0 50.0 ",
            "dots are 4 px whatever the zoom, on their own layer"
        );
    }

    /// Thumbnails ready or not; names from the hash's first digits.
    struct FakeImages {
        ready: bool,
    }

    impl RowImages for FakeImages {
        fn thumbnail(&self, _: &ContentHash) -> (slint::Image, bool) {
            (slint::Image::default(), self.ready)
        }

        fn name(&self, hash: &ContentHash) -> String {
            format!("asset {}", &hash.as_str()[7..9])
        }

        fn picture(&self, _: &Picture) -> slint::Image {
            slint::Image::default()
        }
    }

    fn hash(n: u8) -> ContentHash {
        ContentHash::parse(&format!("sha256-{}", format!("{n:02x}").repeat(32))).unwrap()
    }

    fn row(w: &Widget) -> PanelWidget {
        widget_row(&FakeImages { ready: true }, w).0
    }

    fn texts(m: &ModelRc<SharedString>) -> Vec<String> {
        m.iter().map(|s| s.to_string()).collect()
    }

    fn number_widget(value: f64) -> Widget {
        Widget::Number {
            id: "width".into(),
            label: "Width".into(),
            min: 0.25,
            max: 4.0,
            limit: 20.0,
            value,
            scale: 5.0,
            unit: "ft".into(),
        }
    }

    #[test]
    fn captions_hints_and_buttons_get_their_kind_and_text() {
        let caption = row(&Widget::Caption("New walls".into()));
        assert_eq!((caption.kind, caption.label.as_str()), (0, "New walls"));
        let hint = row(&Widget::Hint("Click to place".into()));
        assert_eq!((hint.kind, hint.label.as_str()), (1, "Click to place"));
        let button = row(&Widget::Button {
            id: "fix".into(),
            label: "Fix overlaps".into(),
            enabled: false,
        });
        assert_eq!(button.kind, 4);
        assert_eq!(
            (button.id.as_str(), button.label.as_str()),
            ("fix", "Fix overlaps")
        );
        assert!(!button.enabled);
    }

    #[test]
    fn menus_carry_their_options_and_choice() {
        let menu = row(&Widget::Menu {
            id: "blocks".into(),
            options: vec!["Wall".into(), "Terrain".into()],
            selected: 1,
        });
        assert_eq!(
            (menu.kind, menu.id.as_str(), menu.selected),
            (2, "blocks", 1)
        );
        assert_eq!(texts(&menu.options), ["Wall", "Terrain"]);
    }

    #[test]
    fn sliders_carry_their_range_and_value() {
        let slider = row(&Widget::Slider {
            id: "strength".into(),
            label: "Strength".into(),
            min: 0.05,
            max: 1.0,
            value: 0.5,
        });
        assert_eq!((slider.kind, slider.label.as_str()), (3, "Strength"));
        assert_eq!((slider.min, slider.max, slider.value), (0.05, 1.0, 0.5));
    }

    #[test]
    fn numbers_show_the_scaled_value_and_keep_the_slider_in_range() {
        let n = row(&number_widget(1.5));
        assert_eq!(
            (n.kind, n.id.as_str(), n.label.as_str()),
            (10, "width", "Width")
        );
        assert_eq!(n.text.as_str(), "7.5", "1.5 cells at 5 ft per cell");
        assert_eq!(n.placeholder.as_str(), "ft");
        assert_eq!((n.min, n.max, n.value), (0.25, 4.0, 1.5));
        let beyond = row(&number_widget(10.0));
        assert_eq!(
            beyond.text.as_str(),
            "50",
            "the field shows the typed value"
        );
        assert_eq!(beyond.value, 4.0, "the slider stops at its end");
    }

    #[test]
    fn numbers_show_at_most_two_decimals_and_none_needless() {
        assert_eq!(number(2.5), "2.5");
        assert_eq!(number(40.0), "40");
        assert_eq!(number(1.0 / 3.0), "0.33");
        assert_eq!(number(-0.0001), "0", "no negative zero");
    }

    #[test]
    fn typed_numbers_are_divided_by_the_scale_and_kept_within_bounds() {
        let widgets = [Widget::Caption("Size".into()), number_widget(1.0)];
        assert_eq!(
            typed_value(&widgets, "width", "10"),
            Some(2.0),
            "10 ft = 2 cells"
        );
        assert_eq!(
            typed_value(&widgets, "width", " 7,5 "),
            Some(1.5),
            "decimal comma"
        );
        assert_eq!(
            typed_value(&widgets, "width", "500"),
            Some(20.0),
            "up to the limit"
        );
        assert_eq!(
            typed_value(&widgets, "width", "0"),
            Some(0.25),
            "at least the minimum"
        );
        assert_eq!(typed_value(&widgets, "width", "wide"), None);
        assert_eq!(typed_value(&widgets, "width", "inf"), None);
        assert_eq!(
            typed_value(&widgets, "height", "10"),
            None,
            "another widget"
        );
    }

    #[test]
    fn text_fields_are_single_or_multi_line() {
        let field = |multiline| {
            row(&Widget::TextField {
                id: "label".into(),
                label: "Label".into(),
                value: "Stairs".into(),
                placeholder: "Name".into(),
                multiline,
            })
        };
        let single = field(false);
        assert_eq!(single.kind, 5);
        assert_eq!(
            (single.text.as_str(), single.placeholder.as_str()),
            ("Stairs", "Name")
        );
        assert_eq!(field(true).kind, 6);
    }

    #[test]
    fn asset_entries_show_names_captions_and_colour_dots() {
        let red = Color::rgb(200, 0, 0);
        let widget = Widget::Assets {
            id: "slots".into(),
            items: vec![
                AssetItem {
                    asset: Some(hash(0xab)),
                    caption: "Slot 1 · base".into(),
                    empty: String::new(),
                    selected: true,
                    color: Some(red),
                    adds: false,
                },
                AssetItem {
                    asset: None,
                    caption: "New slot".into(),
                    empty: "Click an asset".into(),
                    selected: false,
                    color: None,
                    adds: true,
                },
            ],
            empty: "No slots".into(),
            removable: true,
            drops: Drops::Items,
        };
        let (assets, ready) = widget_row(&FakeImages { ready: true }, &widget);
        assert!(ready);
        assert_eq!((assets.kind, assets.id.as_str()), (8, "slots"));
        assert_eq!(assets.placeholder.as_str(), "No slots");
        assert!(assets.removable);
        let items: Vec<PanelAsset> = assets.assets.iter().collect();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].name.as_str(), "asset ab");
        assert_eq!(items[0].caption.as_str(), "Slot 1 · base");
        assert!(items[0].filled && items[0].selected && items[0].has_dot);
        assert_eq!(items[0].dot, slint::Color::from_rgb_u8(200, 0, 0));
        assert_eq!(
            items[1].name.as_str(),
            "Click an asset",
            "the empty entry's text"
        );
        assert!(!items[1].filled && !items[1].has_dot);
        assert!(items[1].adds && !items[0].adds, "the entry that adds one");
        assert_eq!(
            items[1].dot,
            slint::Color::default(),
            "no colour: transparent"
        );
    }

    #[test]
    fn asset_rows_are_not_ready_while_a_thumbnail_decodes() {
        let widget = Widget::Assets {
            id: "mix".into(),
            items: vec![AssetItem {
                asset: Some(hash(1)),
                ..AssetItem::default()
            }],
            empty: String::new(),
            removable: false,
            drops: Drops::Widget,
        };
        let (_, ready) = widget_row(&FakeImages { ready: false }, &widget);
        assert!(
            !ready,
            "the row is pushed again once the thumbnail is there"
        );
        let (_, ready) = widget_row(&FakeImages { ready: false }, &Widget::Hint("x".into()));
        assert!(ready, "rows without thumbnails are always ready");
    }

    #[test]
    fn images_and_lists_get_their_kind() {
        let picture = Picture(Arc::new(DecodedImage {
            width: 1,
            height: 1,
            rgba: vec![0; 4],
        }));
        let image = row(&Widget::Image {
            picture,
            rotation: 90.0,
        });
        assert_eq!((image.kind, image.rotation), (9, 90.0));
        let list = row(&Widget::List {
            id: "notes".into(),
            rows: vec![ListRow {
                key: "1".into(),
                label: "Trap door".into(),
                selected: true,
            }],
            empty: "No notes".into(),
        });
        assert_eq!((list.kind, list.id.as_str()), (7, "notes"));
        assert_eq!(list.placeholder.as_str(), "No notes");
        let rows: Vec<PanelItem> = list.rows.iter().collect();
        assert_eq!(rows.len(), 1);
        assert_eq!(
            (
                rows[0].key.as_str(),
                rows[0].label.as_str(),
                rows[0].selected
            ),
            ("1", "Trap door", true)
        );
    }

    fn assets_widget(count: usize, drops: Drops) -> Widget {
        Widget::Assets {
            id: "slots".into(),
            items: vec![AssetItem::default(); count],
            empty: String::new(),
            removable: false,
            drops,
        }
    }

    /// Panel row 3 at window y 100..300.
    const AREA: Rect = Rect {
        min: Point { x: 0.0, y: 100.0 },
        max: Point { x: 250.0, y: 300.0 },
    };

    #[test]
    fn drops_on_entries_land_on_the_entry_under_the_cursor() {
        let slots = assets_widget(3, Drops::Items);
        let at = |y| drop_spot(&slots, 3, AREA, Point::new(50.0, y));
        assert_eq!(
            at(104.0),
            Some((3, Some(0))),
            "first entry, below the padding"
        );
        assert_eq!(at(155.0), Some((3, Some(0))), "in the gap after it");
        assert_eq!(at(156.0), Some((3, Some(1))), "48 px entries, 4 px apart");
        assert_eq!(at(230.0), Some((3, Some(2))), "the last entry: 208..256");
        assert_eq!(at(102.0), None, "in the padding above the first entry");
        assert_eq!(at(260.0), None, "below the last entry");
    }

    #[test]
    fn drops_on_whole_widgets_name_only_the_row() {
        let list = assets_widget(0, Drops::Widget);
        assert_eq!(
            drop_spot(&list, 2, AREA, Point::new(5.0, 290.0)),
            Some((2, None))
        );
    }

    #[test]
    fn rows_of_sliders_stay_side_by_side_and_other_rows_are_unpacked() {
        let slider = |id: &str| Widget::Slider {
            id: id.into(),
            label: id.into(),
            min: 0.0,
            max: 1.0,
            value: 0.5,
        };
        let button = Widget::Button {
            id: "b".into(),
            label: "B".into(),
            enabled: true,
        };
        let mut panel = Panel::new(vec![
            Widget::Caption("New".into()),
            Widget::Row(vec![slider("a"), button.clone()]),
            Widget::Row(vec![slider("c"), slider("d")]),
            Widget::Hint("Selected".into()),
        ]);
        panel.selected_from = Some(3);
        panel.footer_from = Some(2);
        let shown = unpack_rows(panel);
        assert_eq!(shown.widgets.len(), 5, "the mixed row unpacked");
        assert_eq!(shown.widgets[1], slider("a"));
        assert_eq!(shown.widgets[2], button);
        assert!(matches!(&shown.widgets[3], Widget::Row(ws) if ws.len() == 2));
        assert_eq!(shown.footer_from, Some(3), "still at the slider row");
        assert_eq!(shown.selected_from, Some(4), "still at the hint");
        let data = row(&shown.widgets[3]);
        assert_eq!((data.kind, data.cells.row_count()), (13, 2));
    }

    #[test]
    fn other_widgets_take_no_drops() {
        let p = Point::new(50.0, 150.0);
        assert_eq!(drop_spot(&assets_widget(3, Drops::None), 0, AREA, p), None);
        assert_eq!(
            drop_spot(&Widget::Caption("Slots".into()), 0, AREA, p),
            None
        );
    }

    #[test]
    fn guides_span_the_whole_view() {
        let out = paths(&[
            Shape::Guide {
                vertical: true,
                at: 4.0,
            },
            Shape::Guide {
                vertical: false,
                at: 2.0,
            },
        ]);
        assert_eq!(out[8], "M 40.0 0 L 40.0 100.0 M 0 20.0 L 200.0 20.0 ");
    }
}
