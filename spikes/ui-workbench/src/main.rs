//! Spike: the workbench desktop layout (ADR-0059) built from
//! `sloth-ui-proto` (ADR-0060), with MapSloth's real tools and panels.
//!
//! Answers: do docks with draggable dividers, folding and a saved layout
//! work in Slint; custom scrollbars (also over a virtualised list); vertical
//! labels; bundled fonts; tokens generated from `tokens.json` and shared
//! through Slint library paths; data-described tool panels split into the
//! tools dock ("New …") and the inspector ("Selected …").

use std::{cell::RefCell, fs, path::PathBuf, rc::Rc, sync::Arc};

use mapsloth_application::{
    camera::Camera,
    ports::{AssetError, AssetImages, AssetLookup, DecodedImage, PrefabInfo, PrefabStore, RepositoryError},
    selection::Selection,
    snap::SnapSettings,
};
use mapsloth_domain::{
    geometry::Point,
    id::{LayerId, SceneId},
    scene::{ContentHash, Grid, Layer, LayerKind, Scene},
};
use mapsloth_plugin_api::{Tool, ToolView, Widget};
use serde::{Deserialize, Serialize};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

slint::include_modules!();

struct NoPrefabs;

impl PrefabStore for NoPrefabs {
    fn save(&self, _prefab: &Scene) -> Result<String, RepositoryError> {
        Ok(String::new())
    }
    fn list(&self) -> Result<Vec<PrefabInfo>, RepositoryError> {
        Ok(Vec::new())
    }
    fn load(&self, _key: &str) -> Result<Scene, RepositoryError> {
        Ok(empty_scene())
    }
    fn remove(&self, _key: &str) -> Result<(), RepositoryError> {
        Ok(())
    }
}

fn empty_scene() -> Scene {
    Scene::new(
        SceneId(1),
        "spike",
        Grid::default(),
        Point::new(30.0, 20.0),
        vec![Layer::new(LayerId(2), "Floor", LayerKind::Raster), Layer::new(LayerId(1), "Objects", LayerKind::Objects)],
    )
}

struct NoImages;

impl AssetImages for NoImages {
    fn decode(&self, hash: &ContentHash, _max_side: u32) -> Result<DecodedImage, AssetError> {
        Err(AssetError::UnknownAsset(hash.clone()))
    }
}

struct NoAssets;

impl AssetLookup for NoAssets {
    fn base_size(&self, _hash: &ContentHash) -> Point {
        Point::new(1.0, 1.0)
    }
    fn texture(&self, _hash: &ContentHash) -> Option<Arc<DecodedImage>> {
        None
    }
    fn colorable(&self, _hash: &ContentHash) -> bool {
        false
    }
}

/// Line icons (24 grid) per tool id; the app would get these from the tools.
fn icon(id: &str) -> &'static str {
    match id.trim_start_matches("mapsloth.") {
        "select" => "M5 3l14 8-6 2-2 6z",
        "pan" => "M12 3v18M3 12h18M12 3l-3 3M12 3l3 3M12 21l-3-3M12 21l3-3M3 12l3-3M3 12l3 3M21 12l-3-3M21 12l-3 3",
        "place" => "M12 3l8 4.5v9L12 21l-8-4.5v-9zM12 12l8-4.5M12 12v9M12 12L4 7.5",
        "scatter" => "M6 6h.01M12 8h.01M18 5h.01M8 13h.01M15 14h.01M5 19h.01M11 18h.01M18 19h.01",
        "stamp" => "M9 3h6v5l3 3v3H6v-3l3-3zM5 18h14v3H5z",
        "break" => "M4 4l7 7-3 3 5 7M14 4l-2 6 5 2-1 8",
        "fill" => "M3 3h18v18H3zM3 9l6-6M3 15L15 3M3 21L21 3M9 21l12-12M15 21l6-6",
        "terrain" => "M18 3l3 3-9 9-3-3zM9 12c-3 0-5 2-5 5 0 2-1 3-1 4 4 0 9-1 9-6",
        "liquid" => "M12 3c-4 6-6 9-6 12a6 6 0 0 0 12 0c0-3-2-6-6-12z",
        "path" => "M4 21c2-6 6-6 8-9s2-6 8-9",
        "wall" => "M3 6h18v12H3zM3 12h18M9 6v6M15 12v6",
        "door" => "M6 21V3h12v18M3 21h18M14 12h.01",
        "portal" => "M8 21V9a4 4 0 0 1 8 0v12M4 21h16",
        "light" => "M12 3a6 6 0 0 0-4 10.5V17h8v-3.5A6 6 0 0 0 12 3zM9 21h6",
        "note" => "M5 3h10l4 4v14H5zM9 11h6M9 15h6",
        _ => "M4 4h16v16H4z",
    }
}

fn s(text: &str) -> SharedString {
    text.into()
}

fn row(kind: i32) -> PanelRow {
    PanelRow { kind, scale: 1.0, enabled: true, ..Default::default() }
}

/// A tool's panel widget as a row the window draws.
fn panel_row(widget: &Widget) -> PanelRow {
    match widget {
        Widget::Caption(text) => PanelRow { label: s(&text.to_uppercase()), ..row(0) },
        Widget::Hint(text) => PanelRow { label: s(text), ..row(1) },
        Widget::Menu { id, options, selected } => PanelRow {
            id: s(id),
            options: ModelRc::new(VecModel::from(options.iter().map(|o| s(o)).collect::<Vec<_>>())),
            selected: *selected as i32,
            ..row(2)
        },
        Widget::Slider { id, label, min, max, value } => {
            PanelRow { id: s(id), label: s(label), min: *min as f32, max: *max as f32, value: *value as f32, ..row(3) }
        }
        Widget::Number { id, label, min, max, value, scale, unit, .. } => PanelRow {
            id: s(id),
            label: s(label),
            min: *min as f32,
            max: *max as f32,
            value: *value as f32,
            scale: *scale as f32,
            unit: s(unit),
            ..row(4)
        },
        Widget::Button { id, label, enabled } => PanelRow { id: s(id), label: s(label), enabled: *enabled, ..row(5) },
        Widget::TextField { id, label, value, .. } => PanelRow { id: s(id), label: s(label), text: s(value), ..row(6) },
        Widget::Assets { id, items, empty, .. } => {
            let text = items.iter().map(|i| i.caption.as_str()).filter(|c| !c.is_empty()).collect::<Vec<_>>().join(", ");
            PanelRow { id: s(id), text: s(if text.is_empty() { empty } else { &text }), ..row(7) }
        }
        Widget::Image { .. } => PanelRow { label: s("image"), ..row(8) },
        Widget::List { id, .. } => PanelRow { id: s(id), label: s("list"), ..row(9) },
    }
}

fn group_title(group: &str) -> String {
    match group {
        "view" => "VIEW".into(),
        "objects" => "OBJECTS".into(),
        "ground" => "GROUND".into(),
        "structure" => "STRUCTURE".into(),
        "notes" => "LIGHT AND NOTES".into(),
        other => other.to_uppercase(),
    }
}

/// The dock layout, saved whenever it changes (in the app: `settings.json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Layout {
    left_w: f32,
    right_w: f32,
    bottom_h: f32,
    inspector_h: f32,
    left_folded: bool,
    right_folded: bool,
    bottom_folded: bool,
    library_side: String,
    thumb: f32,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            left_w: 300.0,
            right_w: 340.0,
            bottom_h: 320.0,
            inspector_h: 360.0,
            left_folded: false,
            right_folded: false,
            bottom_folded: false,
            library_side: "bottom".into(),
            thumb: 96.0,
        }
    }
}

fn layout_path() -> PathBuf {
    std::env::var_os("SPIKE_LAYOUT").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("layout.json"))
}

fn load_layout() -> Layout {
    fs::read_to_string(layout_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn apply_layout(ui: &Workbench, l: &Layout) {
    ui.set_left_w(l.left_w);
    ui.set_right_w(l.right_w);
    ui.set_bottom_h(l.bottom_h);
    ui.set_inspector_h(l.inspector_h);
    ui.set_left_folded(l.left_folded);
    ui.set_right_folded(l.right_folded);
    ui.set_bottom_folded(l.bottom_folded);
    ui.set_library_side(s(&l.library_side));
    ui.set_thumb(l.thumb);
}

fn read_layout(ui: &Workbench) -> Layout {
    Layout {
        left_w: ui.get_left_w(),
        right_w: ui.get_right_w(),
        bottom_h: ui.get_bottom_h(),
        inspector_h: ui.get_inspector_h(),
        left_folded: ui.get_left_folded(),
        right_folded: ui.get_right_folded(),
        bottom_folded: ui.get_bottom_folded(),
        library_side: ui.get_library_side().to_string(),
        thumb: ui.get_thumb(),
    }
}

struct State {
    tools: Vec<Box<dyn Tool>>,
    scene: Scene,
    selection: Selection,
}

fn show_tool(ui: &Workbench, state: &State, id: &str) {
    let Some(tool) = state.tools.iter().find(|t| t.id() == id) else { return };
    let view = ToolView {
        scene: &state.scene,
        selection: &state.selection,
        camera: Camera::default(),
        view_size: Point::new(1200.0, 800.0),
        snap: SnapSettings::default(),
        assets: &NoAssets,
        picked_asset: None,
        color: None,
        target_layer: None,
    };
    let panel = tool.panel(&view);
    let split = panel.selected_from.unwrap_or(panel.widgets.len());
    let new: Vec<PanelRow> = panel.widgets[..split].iter().map(panel_row).collect();
    let selected: Vec<PanelRow> = panel.widgets[split..].iter().map(panel_row).collect();
    ui.set_tool(s(id));
    ui.set_tool_label(s(&tool.name().to_lowercase()));
    ui.set_tool_key(s(&tool.shortcut().map(|c| c.to_uppercase().to_string()).unwrap_or_default()));
    ui.set_hint(s(&format!("{}: {}", tool.name(), tool.hint())));
    ui.set_new_rows(ModelRc::new(VecModel::from(new)));
    ui.set_selected_rows(ModelRc::new(VecModel::from(selected)));
}

fn main() -> Result<(), slint::PlatformError> {
    let tools = mapsloth_tools::built_in(Box::new(NoPrefabs), Arc::new(NoImages));
    let mut groups: Vec<(String, Vec<ToolItem>)> = Vec::new();
    for tool in &tools {
        let item = ToolItem {
            id: s(tool.id()),
            label: s(tool.name()),
            key: s(&tool.shortcut().map(|c| c.to_uppercase().to_string()).unwrap_or_default()),
            icon: s(icon(tool.id())),
        };
        match groups.iter_mut().find(|(g, _)| g == tool.group()) {
            Some((_, items)) => items.push(item),
            None => groups.push((tool.group().to_string(), vec![item])),
        }
    }
    let ui = Workbench::new()?;
    ui.set_groups(ModelRc::new(VecModel::from(
        groups
            .into_iter()
            .map(|(name, items)| ToolGroup { name: s(&group_title(&name)), tools: ModelRc::new(VecModel::from(items)) })
            .collect::<Vec<_>>(),
    )));
    apply_layout(&ui, &load_layout());
    let state = Rc::new(RefCell::new(State { tools, scene: empty_scene(), selection: Selection::default() }));
    show_tool(&ui, &state.borrow(), "mapsloth.wall");

    let weak = ui.as_weak();
    let st = state.clone();
    ui.on_pick_tool(move |id| {
        if let Some(ui) = weak.upgrade() {
            show_tool(&ui, &st.borrow(), &id);
        }
    });
    let weak = ui.as_weak();
    ui.on_layout_changed(move || {
        if let Some(ui) = weak.upgrade() {
            let layout = read_layout(&ui);
            if let Err(e) = fs::write(layout_path(), serde_json::to_string_pretty(&layout).unwrap()) {
                eprintln!("layout not saved: {e}");
            }
        }
    });
    ui.run()
}
