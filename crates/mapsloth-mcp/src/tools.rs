//! The MCP tools. Each runs its work on the app's main thread through the
//! [`Host`] and answers with JSON text (or an image). Coordinates are grid
//! cells (x right, y down, (0, 0) the map's top-left corner); ids are the
//! 32-digit hex strings the tools return.

use mapsloth_application::{
    bake::{BakeOptions, bake, bake_levels, bake_levels_split},
    breaking,
    document::place_object,
    doors, fills,
    fluids::{self, FluidField, LiquidBrush, LiquidEraser},
    layers, levels, lights, notes, paths, portals,
    ports::{AssetQuery, DecodedImage, FacetCount},
    prefabs,
    scatter::{Rng, Scatter, scatter},
    selection::{self, Selection},
    snap::SnapMode,
    terrain::{self, Brush},
    walls::{self, WallLook, WallSnap, hang_on_wall},
};
use mapsloth_domain::{
    color::{Appearance, Color},
    command::{
        CommandError, MAX_MAP_CELLS, ResizeMapCommand, SetDarknessCommand, SetGridCommand,
        SetLayerCommand,
    },
    door::{DoorKind, DoorState},
    fill::rectangle,
    fluid::FluidKind,
    geometry::{Point, Rect, Transform},
    id::{
        AnchorId, DoorId, FillId, LayerId, LevelId, LightId, NoteId, ObjectId, PathId, PortalId,
        WallId,
    },
    note::Note,
    portal::{Anchor, Target, Trigger},
    scene::{ContentHash, GridKind, LayerKind, Scene},
    terrain::MAX_SLOTS,
    wall::Blocking,
};
use std::{
    cmp::Reverse,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};

use mapsloth_plugin_api::{DocumentState, Documents, Host, HostContext, HostGone, export_path};
use rmcp::{
    ServerHandler,
    handler::server::wrapper::Parameters,
    model::{
        CallToolResult, ContentBlock as Content, Implementation, ServerCapabilities, ServerConfig,
    },
    schemars, tool, tool_handler, tool_router,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tokio::task;

use crate::{Ports, lighting, overlay, params::*, png, snapshot::AssetFacts};

/// How far (cells) from a wall a wall-mounted asset still hangs on it.
const WALL_REACH: f64 = 1.0;

/// Longest side of a screenshot in pixels.
const MAX_SIDE: f64 = 2048.0;

/// The MCP server's tools, one instance per client session.
#[derive(Clone)]
pub struct MapSlothMcp {
    host: Host,
    /// Images, prefabs and exporters, used on the server's threads.
    ports: Arc<Ports>,
}

fn ok(value: Value) -> CallToolResult {
    // Compact: the reader is a model, and every byte costs context.
    let text = serde_json::to_string(&value).unwrap_or_else(|e| e.to_string());
    CallToolResult::success(vec![Content::text(text)])
}

fn fail(message: impl Into<String>) -> CallToolResult {
    CallToolResult::error(vec![Content::text(message.into())])
}

fn id_text(id: u128) -> String {
    format!("{id:032x}")
}

fn parse_id(text: &str) -> Result<u128, String> {
    u128::from_str_radix(text.trim(), 16).map_err(|_| format!("not an id: {text}"))
}

fn parse_color(text: Option<&str>) -> Result<Option<Color>, String> {
    match text.map(str::trim) {
        None | Some("") => Ok(None),
        Some(t) => {
            let hex = if t.starts_with('#') {
                t.to_string()
            } else {
                format!("#{t}")
            };
            Color::from_hex(&hex)
                .map(Some)
                .ok_or_else(|| format!("not a colour: {t} (use #rrggbb)"))
        }
    }
}

/// The files named like `path` (same stem) next to it, written since
/// `started`: what an export wrote, whatever its format names them.
fn written_since(path: &Path, started: SystemTime) -> Vec<PathBuf> {
    let (Some(dir), Some(stem)) = (path.parent(), path.file_stem()) else {
        return vec![path.to_path_buf()];
    };
    let stem = stem.to_string_lossy();
    // File times can be coarser than the clock.
    let since = started - Duration::from_secs(2);
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(stem.as_ref()))
        .filter(|e| {
            e.metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t >= since)
        })
        .map(|e| e.path())
        .collect();
    files.sort();
    files
}

/// `text` as an absolute path to a map file with `extension`.
fn map_file(text: &str, extension: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(text);
    if !path.is_absolute() {
        return Err("give an absolute path".into());
    }
    if path.extension().and_then(|e| e.to_str()) != Some(extension) {
        return Err(format!("the file must end in .{extension}"));
    }
    Ok(path)
}

/// Whether the open map may be dropped: no unsaved changes, or the
/// caller says to discard them.
fn may_drop(state: DocumentState, discard: Option<bool>) -> Result<(), String> {
    if state.dirty && !discard.unwrap_or(false) {
        return Err(format!(
            "\"{}\" has unsaved changes: save_map first, or ask the user and pass discard_changes: true",
            state.title
        ));
    }
    Ok(())
}

/// `text` as an asset hash, if given.
fn optional_hash(text: Option<&str>) -> Result<Option<ContentHash>, String> {
    text.map(|t| ContentHash::parse(t).ok_or_else(|| format!("not an asset hash: {t}")))
        .transpose()
}

fn parse_trigger(name: &str) -> Result<Trigger, String> {
    match name {
        "enter" => Ok(Trigger::Enter),
        "interact" => Ok(Trigger::Interact),
        "gm" => Ok(Trigger::Gm),
        other => Err(format!("unknown trigger {other}")),
    }
}

fn parse_blocking(name: &str) -> Result<Blocking, String> {
    match name {
        "wall" => Ok(Blocking::WALL),
        "terrain" => Ok(Blocking::TERRAIN),
        "invisible" => Ok(Blocking::INVISIBLE),
        "ethereal" => Ok(Blocking::ETHEREAL),
        other => Err(format!("unknown wall kind {other}")),
    }
}

fn blocking_name(b: Blocking) -> &'static str {
    match b {
        b if b == Blocking::WALL => "wall",
        b if b == Blocking::TERRAIN => "terrain",
        b if b == Blocking::INVISIBLE => "invisible",
        b if b == Blocking::ETHEREAL => "ethereal",
        _ => "custom",
    }
}

fn door_kind(name: Option<&str>) -> Result<DoorKind, String> {
    Ok(match name.unwrap_or("door") {
        "door" => DoorKind::Door,
        "window" => DoorKind::Window,
        "secret" => DoorKind::Secret,
        "portcullis" => DoorKind::Portcullis,
        "gate" => DoorKind::Gate,
        other => return Err(format!("unknown door kind {other}")),
    })
}

fn asset_name(cx: &HostContext, hash: &ContentHash) -> String {
    cx.library
        .asset(hash)
        .ok()
        .flatten()
        .map_or_else(|| "missing asset".to_string(), |a| a.name)
}

/// A selection of the objects `ids` (all must exist).
fn selection_of(scene: &Scene, ids: &[String]) -> Result<Selection, String> {
    let mut objects = Vec::new();
    for text in ids {
        let id = ObjectId(parse_id(text)?);
        if scene.object(id).is_none() {
            return Err(format!("no object {text} on the current level"));
        }
        objects.push(id);
    }
    let mut selection = Selection::default();
    selection.set(objects);
    Ok(selection)
}

/// Commits an edit's transaction if it worked, else takes it back.
fn finish(cx: &mut HostContext, result: Result<Value, CommandError>) -> CallToolResult {
    match result {
        Ok(value) => {
            cx.editor.commit_transaction();
            ok(value)
        }
        Err(e) => {
            let _ = cx.editor.rollback_transaction();
            fail(e.to_string())
        }
    }
}

fn points_of(points: &[[f64; 2]]) -> Vec<Point> {
    points.iter().map(|&[x, y]| Point::new(x, y)).collect()
}

/// Dabs along `points`, at most `spacing` apart, starting at the first.
fn stroke(points: &[Point], spacing: f64) -> Vec<Point> {
    let mut out: Vec<Point> = points.first().copied().into_iter().collect();
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let steps = ((b.x - a.x).hypot(b.y - a.y) / spacing).ceil().max(1.0) as usize;
        out.extend((1..=steps).map(|i| {
            let t = i as f64 / steps as f64;
            Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
        }));
    }
    out
}

fn level_name(scene: &Scene, id: LevelId) -> Option<String> {
    scene
        .levels()
        .iter()
        .find(|l| l.id == id)
        .map(|l| l.name.clone())
}

/// `[x, y, width, height]`.
fn rect_json(r: Rect) -> Value {
    json!([r.min.x, r.min.y, r.max.x - r.min.x, r.max.y - r.min.y])
}

/// The layer named `name` that holds objects, or the app's object layer.
fn object_layer(cx: &HostContext, name: Option<&str>) -> Result<LayerId, String> {
    match name {
        None => cx
            .target_layer
            .ok_or_else(|| "the map has no layer for objects".to_string()),
        Some(name) => cx
            .editor
            .scene()
            .layers
            .iter()
            .find(|l| l.name.eq_ignore_ascii_case(name.trim()))
            .map(|l| l.id)
            .ok_or_else(|| format!("no layer named {name}")),
    }
}

/// How `color` shows on `asset`: as mask colour or tint, if it takes one.
fn appearance(cx: &HostContext, asset: &ContentHash, color: Option<Color>) -> Appearance {
    Appearance {
        mask_color: color.filter(|_| cx.assets.colorable(asset)),
        tint: color.filter(|_| cx.assets.tintable(asset)),
    }
}

/// The layers bottom first, with their roles.
fn layer_names(scene: &Scene) -> Vec<Value> {
    scene
        .layers
        .iter()
        .map(|l| json!({ "name": l.name, "kind": format!("{:?}", l.kind) }))
        .collect()
}

fn layer_named(scene: &Scene, name: &str) -> Option<LayerId> {
    scene
        .layers
        .iter()
        .find(|l| l.name.eq_ignore_ascii_case(name.trim()))
        .map(|l| l.id)
}

fn layer_kind(name: &str) -> Result<LayerKind, String> {
    match name {
        "floor" => Ok(LayerKind::Raster),
        "objects" => Ok(LayerKind::Objects),
        "overhead" => Ok(LayerKind::Overhead),
        "gm" => Ok(LayerKind::Gm),
        other => Err(format!(
            "unknown layer kind {other}: use floor, objects, overhead or gm"
        )),
    }
}

fn level_named(scene: &Scene, name: &str) -> Option<LevelId> {
    let name = name.trim();
    scene
        .levels()
        .iter()
        .find(|l| l.name.eq_ignore_ascii_case(name))
        .map(|l| l.id)
}

fn set_note_texts(
    n: &mut Note,
    key: Option<String>,
    title: Option<String>,
    read_aloud: Option<String>,
    gm_notes: Option<String>,
) {
    if let Some(k) = key {
        n.key = k;
    }
    if let Some(t) = title {
        n.title = t;
    }
    if let Some(r) = read_aloud {
        n.read_aloud = r;
    }
    if let Some(g) = gm_notes {
        n.gm_notes = g;
    }
}

/// The map's state for an assistant.
fn map_info(cx: &HostContext) -> Value {
    let scene = cx.editor.scene();
    json!({
        "name": scene.name,
        "size_cells": [scene.size.x, scene.size.y],
        "grid": {
            "kind": format!("{:?}", scene.grid.kind),
            "cell_size": scene.grid.cell_size,
            "unit": format!("{:?}", scene.grid.unit),
        },
        "levels": scene.levels().iter().map(|l| json!({
            "name": l.name,
            "current": l.id == scene.level.id,
            "elevation": l.elevation,
            "height": l.height,
        })).collect::<Vec<_>>(),
        // Bottom first: later layers are drawn over earlier ones.
        "layers": scene.layers.iter().map(|l| json!({
            "name": l.name,
            "kind": format!("{:?}", l.kind),
            "visible": l.visible,
            "opacity": l.opacity,
        })).collect::<Vec<_>>(),
        "current_level": {
            "objects": scene.objects.len(),
            "walls": scene.level_walls().count(),
            "doors": scene.level_doors().count(),
            "lights": scene.level_lights().count(),
            "notes": scene.level_notes().count(),
            "fills": scene.fills.len(),
            "paths": scene.paths.len(),
            "portals": scene.level_portals().count(),
            "liquid_areas": scene.fluids.len(),
            "terrain_slots": scene.terrain.as_ref().map(|t| {
                t.slots.iter().map(|s| s.as_ref().map(ContentHash::as_str)).collect::<Vec<_>>()
            }),
            // Plain colours of slots without a texture.
            "terrain_colors": scene.terrain.as_ref().map(|t| {
                t.colors.iter().map(|c| c.map(Color::to_hex)).collect::<Vec<_>>()
            }),
        },
        "selected_objects": cx.selection.ids().iter().map(|id| id_text(id.0)).collect::<Vec<_>>(),
        "can_undo": cx.editor.undo_label(),
        "can_redo": cx.editor.redo_label(),
    })
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ListObjects {
    /// Skip this many objects (paging); default 0.
    pub offset: Option<usize>,
    /// At most this many objects; default 200.
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ListElements {
    /// What to list (current level): "walls", "doors", "lights", "notes",
    /// "fills", "paths" or "portals".
    pub kind: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SearchAssets {
    /// Search words (name, tag, folder); empty = everything.
    pub query: String,
    /// Only this category (e.g. "objects", "terrain", "walls", "portals").
    pub category: Option<String>,
    /// Only this pack (its id, as asset_overview lists it).
    pub pack: Option<String>,
    /// Only assets with at least one of these tags (asset_overview lists them).
    pub tags: Option<Vec<String>>,
    /// Skip this many results (paging); default 0.
    pub offset: Option<usize>,
    /// At most this many results; default 20, at most 100.
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PlaceObject {
    /// The asset's hash, as search_assets returns it.
    pub asset: String,
    /// Centre x in cells.
    pub x: f64,
    /// Centre y in cells.
    pub y: f64,
    /// Clockwise turn in degrees; default 0.
    pub rotation: Option<f64>,
    /// Uniform scale; default 1.
    pub scale: Option<f64>,
    /// Colour for colorable assets, "#rrggbb"; default: the app's palette colour.
    pub color: Option<String>,
    /// The layer's name (e.g. "Overhead"); default the app's object layer.
    pub layer: Option<String>,
    /// Wall-mounted assets (sconces, shelves, banners) near a wall snap
    /// flush to it, facing the room, like in the app; false places freely.
    pub on_wall: Option<bool>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct TransformObjects {
    /// The objects' ids.
    pub ids: Vec<String>,
    /// Move by this many cells to the right.
    pub dx: Option<f64>,
    /// Move by this many cells down.
    pub dy: Option<f64>,
    /// Set the clockwise turn in degrees.
    pub rotation: Option<f64>,
    /// Set the uniform scale.
    pub scale: Option<f64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct RecolorObjects {
    /// The objects' ids.
    pub ids: Vec<String>,
    /// "#rrggbb", or empty for the assets' own colours.
    pub color: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ObjectIds {
    /// The objects' ids.
    pub ids: Vec<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct DrawWall {
    /// Corner points in cells, [[x, y], …], at least two. Points on or near
    /// existing walls join them.
    pub points: Vec<[f64; 2]>,
    /// Close the wall into a loop (a room).
    pub closed: Option<bool>,
    /// What it blocks: "wall" (default), "terrain", "invisible" or "ethereal".
    pub blocks: Option<String>,
    /// A wall texture's hash (search_assets, category "walls") to draw it
    /// with; none: a logical wall only (blocks, but isn't drawn).
    pub texture: Option<String>,
    /// How thick it is drawn, in cells (default: as thick as its texture
    /// is high).
    pub thickness: Option<f64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct AddDoor {
    /// A point on a wall (cells); the door is centred there.
    pub x: f64,
    pub y: f64,
    /// "door" (default), "window", "secret", "portcullis" or "gate".
    pub kind: Option<String>,
    /// Width in cells; default 1.
    pub width: Option<f64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct AddLight {
    /// Position in cells.
    pub x: f64,
    pub y: f64,
    /// Bright radius in cells; default 4.
    pub bright: Option<f64>,
    /// Dim radius in cells; default 8.
    pub dim: Option<f64>,
    /// "#rrggbb"; default warm white.
    pub color: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct Steps {
    /// How many steps; default 1.
    pub steps: Option<usize>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct Screenshot {
    /// Pixels per cell; default 32 (lowered so the longest side stays ≤ 2048).
    pub pixels_per_cell: Option<u32>,
    /// Only this area, [x, y, width, height] in cells; default the whole map.
    pub area: Option<[f64; 4]>,
    /// Draw walls (red), doors (yellow), lights (their colour; a circle
    /// marks the dim radius unless the image is lit), notes (orange dots)
    /// and portals (cyan); default true.
    pub overlay: Option<bool>,
    /// Show the map's darkness and its lights as a VTT would (lights stop
    /// at walls); default false: the export image, fully lit.
    pub lighting: Option<bool>,
}

impl MapSlothMcp {
    /// Tools working on `host`'s map with `ports`.
    pub fn new(host: Host, ports: Arc<Ports>) -> Self {
        Self { host, ports }
    }

    /// Runs `f` on the main thread with the map's file actions.
    async fn on_documents(
        &self,
        f: impl FnOnce(&mut dyn Documents) -> CallToolResult + Send + 'static,
    ) -> CallToolResult {
        let host = self.host.clone();
        task::spawn_blocking(move || host.call_documents(f))
            .await
            .unwrap_or(Err(HostGone))
            .unwrap_or_else(|e| fail(e.to_string()))
    }

    /// Runs `main` on the main thread, then `rest` with its result on a
    /// blocking thread of the server (for slow work that needs no app state).
    async fn on_main_then<T: Send + 'static>(
        &self,
        main: impl FnOnce(&mut HostContext) -> T + Send + 'static,
        rest: impl FnOnce(T, &Ports) -> CallToolResult + Send + 'static,
    ) -> CallToolResult {
        let (host, ports) = (self.host.clone(), self.ports.clone());
        task::spawn_blocking(move || match host.call(main) {
            Ok(value) => rest(value, &ports),
            Err(e) => fail(e.to_string()),
        })
        .await
        .unwrap_or_else(|e| fail(e.to_string()))
    }

    /// Runs `f` on the main thread without blocking the server's runtime.
    async fn on_main(
        &self,
        f: impl FnOnce(&mut HostContext) -> CallToolResult + Send + 'static,
    ) -> CallToolResult {
        let host = self.host.clone();
        task::spawn_blocking(move || host.call(f))
            .await
            .unwrap_or(Err(HostGone))
            .unwrap_or_else(|e| fail(e.to_string()))
    }
}

#[tool_router(vis = "pub(crate)")]
impl MapSlothMcp {
    #[tool(
        description = "The open map: name, size in cells, grid, levels, layers, how many objects/walls/doors/lights/notes the current level has, the selection, and what undo/redo would do."
    )]
    async fn get_map(&self) -> CallToolResult {
        let host = self.host.clone();
        let file = task::spawn_blocking(move || host.call_documents(|d| d.state())).await;
        let Ok(Ok(file)) = file else {
            return fail(HostGone.to_string());
        };
        self.on_main(move |cx| {
            let mut info = map_info(cx);
            info["file"] = json!({
                "path": file.path,
                "title": file.title,
                "unsaved_changes": file.dirty,
            });
            ok(info)
        })
        .await
    }

    #[tool(
        description = "Objects on the current level, bottom to top: id, asset hash and name, centre (cells), rotation, scale, layer and whether it is a broken piece."
    )]
    async fn list_objects(&self, Parameters(p): Parameters<ListObjects>) -> CallToolResult {
        self.on_main(move |cx| {
            let scene = cx.editor.scene();
            let objects: Vec<Value> = scene
                .objects
                .iter()
                .skip(p.offset.unwrap_or(0))
                .take(p.limit.unwrap_or(200))
                .map(|o| {
                    json!({
                        "id": id_text(o.id.0),
                        "asset": o.asset.as_str(),
                        "name": asset_name(cx, &o.asset),
                        "x": o.transform.position.x,
                        "y": o.transform.position.y,
                        "rotation": o.transform.rotation,
                        "scale": [o.transform.scale.x, o.transform.scale.y],
                        "layer": scene.layer(o.layer).map(|l| l.name.clone()),
                        // A broken piece shows only part of its asset.
                        "piece": o.clip.is_some(),
                    })
                })
                .collect();
            ok(json!({ "total": scene.objects.len(), "objects": objects }))
        })
        .await
    }

    #[tool(
        description = "Walls, doors, lights or notes of the current level with their ids and positions (cells)."
    )]
    async fn list_elements(&self, Parameters(p): Parameters<ListElements>) -> CallToolResult {
        self.on_main(move |cx| {
            let scene = cx.editor.scene();
            let items: Vec<Value> = match p.kind.as_str() {
                "walls" => scene
                    .level_walls()
                    .map(|w| {
                        json!({
                            "id": id_text(w.id.0),
                            "points": w.points.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>(),
                            "blocks": blocking_name(w.blocks),
                            "texture": w.style.as_ref().map(ContentHash::as_str),
                            "thickness": walls::drawn_thickness(cx.assets, w),
                        })
                    })
                    .collect(),
                "doors" => scene
                    .level_doors()
                    .map(|d| {
                        let ends = scene.wall(d.wall).and_then(|w| d.endpoints(w));
                        json!({
                            "id": id_text(d.id.0),
                            "kind": format!("{:?}", d.kind).to_lowercase(),
                            "state": format!("{:?}", d.state).to_lowercase(),
                            "ends": ends.map(|(a, b)| [[a.x, a.y], [b.x, b.y]]),
                        })
                    })
                    .collect(),
                "lights" => scene
                    .level_lights()
                    .map(|l| {
                        json!({
                            "id": id_text(l.id.0),
                            "x": l.position.x,
                            "y": l.position.y,
                            "bright": l.bright,
                            "dim": l.dim,
                            "color": l.color.to_hex(),
                            "on": l.on,
                        })
                    })
                    .collect(),
                "notes" => scene
                    .level_notes()
                    .map(|n| {
                        json!({
                            "id": id_text(n.id.0),
                            "key": n.key,
                            "title": n.title,
                            "x": n.position.x,
                            "y": n.position.y,
                        })
                    })
                    .collect(),
                "fills" => scene
                    .fills
                    .iter()
                    .map(|f| {
                        json!({
                            "id": id_text(f.id.0),
                            "texture": f.texture.as_str(),
                            "polygon": f.polygon.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>(),
                        })
                    })
                    .collect(),
                "paths" => scene
                    .paths
                    .iter()
                    .map(|path| {
                        json!({
                            "id": id_text(path.id.0),
                            "texture": path.texture.as_str(),
                            "points": path.points.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>(),
                            "width": path.width,
                        })
                    })
                    .collect(),
                "portals" => scene
                    .level_portals()
                    .map(|portal| {
                        let target = match &portal.target {
                            Target::None => Value::Null,
                            Target::Here(a) => json!({
                                "area": rect_json(a.rect),
                                "level": a.level.and_then(|l| level_name(scene, l)),
                            }),
                            Target::Elsewhere { .. } => json!("another map"),
                        };
                        json!({
                            "id": id_text(portal.id.0),
                            "label": portal.label,
                            "entrance": rect_json(portal.anchor.rect),
                            "target": target,
                            "trigger": format!("{:?}", portal.trigger).to_lowercase(),
                        })
                    })
                    .collect(),
                other => {
                    return fail(format!(
                        "unknown kind {other}: use walls, doors, lights, notes, fills, paths or portals"
                    ));
                }
            };
            ok(json!(items))
        })
        .await
    }

    #[tool(
        description = "Search the asset library by name, tag or folder. Returns hashes to place, names, categories, packs, size in cells and whether the asset is colorable or hangs on walls."
    )]
    async fn search_assets(&self, Parameters(p): Parameters<SearchAssets>) -> CallToolResult {
        self.on_main(move |cx| {
            let query = AssetQuery {
                text: p.query,
                category: p.category,
                pack: p.pack,
                tags: p.tags.unwrap_or_default(),
                offset: p.offset.unwrap_or(0),
                limit: p.limit.unwrap_or(20).min(100),
            };
            match cx.library.search(&query) {
                Ok(found) => ok(json!(
                    found
                        .iter()
                        .map(|a| {
                            let size = cx.assets.base_size(&a.hash);
                            json!({
                                "hash": a.hash.as_str(),
                                "name": a.name,
                                "category": a.category,
                                "pack": a.pack,
                                "size_cells": [size.x, size.y],
                                "colorable": a.colorable,
                                "tintable": a.tintable,
                                "wall_mounted": a.wall_mounted,
                            })
                        })
                        .collect::<Vec<_>>()
                )),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Place an asset centred at (x, y) on the layer for new objects. One undo step. Returns the new object's id."
    )]
    async fn place_object(&self, Parameters(p): Parameters<PlaceObject>) -> CallToolResult {
        self.on_main(move |cx| {
            let Some(asset) = ContentHash::parse(&p.asset) else {
                return fail(format!("not an asset hash: {}", p.asset));
            };
            let layer = match object_layer(cx, p.layer.as_deref()) {
                Ok(l) => l,
                Err(e) => return fail(e),
            };
            let color = match p.color.as_deref() {
                Some(_) => match parse_color(p.color.as_deref()) {
                    Ok(c) => c,
                    Err(e) => return fail(e),
                },
                None => cx.color,
            };
            let scale = p.scale.unwrap_or(1.0);
            let at = Point::new(p.x, p.y);
            let size = cx.assets.base_size(&asset);
            let size = Point::new(size.x * scale, size.y * scale);
            let hung = (p.on_wall.unwrap_or(true) && cx.assets.wall_mounted(&asset))
                .then(|| hang_on_wall(cx.editor.scene(), at, size, size.y / 2.0 + WALL_REACH))
                .flatten();
            let (position, rotation) = hung.unwrap_or((at, p.rotation.unwrap_or(0.0)));
            let transform = Transform {
                position,
                // `+ 0.0` turns -0 into 0.
                rotation: rotation.rem_euclid(360.0) + 0.0,
                scale: Point::new(scale, scale),
                ..Transform::at(position)
            };
            let appearance = appearance(cx, &asset, color);
            match place_object(cx.editor, cx.ids, layer, asset, transform, appearance) {
                Ok(id) => ok(json!({
                    "id": id_text(id.0),
                    "hung_on_wall": hung.is_some(),
                    "x": position.x,
                    "y": position.y,
                    "rotation": transform.rotation,
                })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Move objects by (dx, dy) cells and/or set their rotation or scale. One undo step."
    )]
    async fn transform_objects(
        &self,
        Parameters(p): Parameters<TransformObjects>,
    ) -> CallToolResult {
        self.on_main(move |cx| {
            let scene = cx.editor.scene();
            let selection = match selection_of(scene, &p.ids) {
                Ok(s) => s,
                Err(e) => return fail(e),
            };
            let transforms: Vec<(ObjectId, Transform)> = selection
                .ids()
                .iter()
                .filter_map(|id| scene.object(*id).map(|o| (*id, o.transform)))
                .map(|(id, mut t)| {
                    t.position = Point::new(
                        t.position.x + p.dx.unwrap_or(0.0),
                        t.position.y + p.dy.unwrap_or(0.0),
                    );
                    if let Some(r) = p.rotation {
                        t.rotation = r.rem_euclid(360.0);
                    }
                    if let Some(s) = p.scale {
                        t.scale = Point::new(s, s);
                    }
                    (id, t)
                })
                .collect();
            let n = transforms.len();
            match selection::set_transforms(cx.editor, "transform objects", transforms) {
                Ok(()) => ok(json!({ "changed": n })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Recolour colorable objects (their red mask) or tint grey textures; an empty colour restores the assets' own colours. One undo step."
    )]
    async fn recolor_objects(&self, Parameters(p): Parameters<RecolorObjects>) -> CallToolResult {
        self.on_main(move |cx| {
            let color = match parse_color(p.color.as_deref()) {
                Ok(c) => c,
                Err(e) => return fail(e),
            };
            let selection = match selection_of(cx.editor.scene(), &p.ids) {
                Ok(s) => s,
                Err(e) => return fail(e),
            };
            match selection::recolor_selection(cx.editor, &selection, cx.assets, color) {
                Ok(n) => ok(json!({ "recolored": n })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Break an object into jagged pieces: around impact points (radial and ring cracks, small shards near the impact) or along a crack line. Pieces stay in place; each is a normal object (the same asset cut to a polygon) you can move, turn or delete. One undo step."
    )]
    async fn break_object(&self, Parameters(p): Parameters<BreakObject>) -> CallToolResult {
        self.on_main(move |cx| {
            let id = match parse_id(&p.id) {
                Ok(id) => ObjectId(id),
                Err(e) => return fail(e),
            };
            let cut = match (p.impacts, p.line) {
                (Some(points), None) if !points.is_empty() => {
                    breaking::Cut::Impacts(points_of(&points))
                }
                (None, Some(points)) if points.len() >= 2 => {
                    breaking::Cut::Line(points_of(&points))
                }
                _ => {
                    return fail("give either impacts (at least one point) or line (at least two)");
                }
            };
            let options = breaking::BreakOptions {
                pieces: p.pieces.unwrap_or(8).clamp(3, 40),
                roughness: p.roughness.unwrap_or(0.5).clamp(0.0, 1.0),
                seed: p.seed.unwrap_or(1),
            };
            match breaking::break_object(cx.editor, cx.ids, cx.assets, id, &cut, options) {
                Ok(pieces) if pieces.is_empty() => {
                    fail("the cut doesn't split the object (impacts or line must lie on it)")
                }
                Ok(pieces) => {
                    cx.selection.retain_visible(cx.editor.scene());
                    ok(json!({
                        "pieces": pieces.iter().map(|id| id_text(id.0)).collect::<Vec<_>>(),
                    }))
                }
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(description = "Delete objects. One undo step.")]
    async fn delete_objects(&self, Parameters(p): Parameters<ObjectIds>) -> CallToolResult {
        self.on_main(move |cx| {
            let mut selection = match selection_of(cx.editor.scene(), &p.ids) {
                Ok(s) => s,
                Err(e) => return fail(e),
            };
            let n = selection.ids().len();
            match selection::delete_selection(cx.editor, &mut selection) {
                Ok(()) => {
                    cx.selection.retain_visible(cx.editor.scene());
                    ok(json!({ "deleted": n }))
                }
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Draw a wall through points (cells); points on existing walls join them. closed=true makes a room. With a wall texture (category \"walls\") it is also drawn on the map, as thick as the texture is high or `thickness` cells, else it only blocks. One undo step."
    )]
    async fn draw_wall(&self, Parameters(p): Parameters<DrawWall>) -> CallToolResult {
        self.on_main(move |cx| {
            if p.points.len() < 2 {
                return fail("a wall needs at least two points");
            }
            let blocks = match parse_blocking(p.blocks.as_deref().unwrap_or("wall")) {
                Ok(b) => b,
                Err(e) => return fail(e),
            };
            let scene = cx.editor.scene();
            let mut snaps: Vec<WallSnap> = p
                .points
                .iter()
                .map(|&[x, y]| {
                    walls::snap_wall_point(scene, Point::new(x, y), 0.05, SnapMode::Off, &[])
                })
                .collect();
            if p.closed.unwrap_or(false)
                && let Some(first) = snaps.first().copied()
            {
                snaps.push(WallSnap::Vertex(first.point()));
            }
            let style = match optional_hash(p.texture.as_deref()) {
                Ok(h) => h,
                Err(e) => return fail(e),
            };
            let look = WallLook {
                style,
                thickness: p.thickness,
            };
            match walls::add_styled_wall(cx.editor, cx.ids, &snaps, blocks, look) {
                Ok(id) => ok(json!({ "id": id_text(id.0) })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Put a door (or window, secret door, portcullis, gate) into the wall at (x, y). One undo step."
    )]
    async fn add_door(&self, Parameters(p): Parameters<AddDoor>) -> CallToolResult {
        self.on_main(move |cx| {
            let kind = match door_kind(p.kind.as_deref()) {
                Ok(k) => k,
                Err(e) => return fail(e),
            };
            let width = p.width.unwrap_or(doors::DOOR_WIDTH);
            match doors::place_door(cx.editor, cx.ids, Point::new(p.x, p.y), 0.5, width, kind) {
                Ok(Some(id)) => ok(json!({ "id": id_text(id.0) })),
                Ok(None) => fail("no wall within half a cell of that point"),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Add a light at (x, y) with bright and dim radii in cells. One undo step."
    )]
    async fn add_light(&self, Parameters(p): Parameters<AddLight>) -> CallToolResult {
        self.on_main(move |cx| {
            let color = match parse_color(p.color.as_deref()) {
                Ok(c) => c,
                Err(e) => return fail(e),
            };
            let at = Point::new(p.x, p.y);
            cx.editor.begin_transaction("add light");
            let result = lights::place_light(cx.editor, cx.ids, at, color).and_then(|id| {
                let (bright, dim) = (p.bright, p.dim);
                lights::edit_light(cx.editor, id, |l| {
                    if let Some(d) = dim {
                        l.dim = d.max(0.0);
                    }
                    if let Some(b) = bright {
                        l.bright = b.max(0.0);
                    }
                    l.bright = l.bright.min(l.dim);
                })
                .map(|()| id)
            });
            match result {
                Ok(id) => {
                    cx.editor.commit_transaction();
                    ok(json!({ "id": id_text(id.0) }))
                }
                Err(e) => {
                    let _ = cx.editor.rollback_transaction();
                    fail(e.to_string())
                }
            }
        })
        .await
    }

    #[tool(description = "Undo the last steps (the user's or yours).")]
    async fn undo(&self, Parameters(p): Parameters<Steps>) -> CallToolResult {
        self.on_main(move |cx| {
            let mut undone = Vec::new();
            for _ in 0..p.steps.unwrap_or(1) {
                let label = cx.editor.undo_label();
                match cx.editor.undo() {
                    Ok(true) => undone.extend(label),
                    Ok(false) => break,
                    Err(e) => return fail(e.to_string()),
                }
            }
            cx.selection.retain_visible(cx.editor.scene());
            ok(json!({ "undone": undone }))
        })
        .await
    }

    #[tool(description = "Redo steps undone before.")]
    async fn redo(&self, Parameters(p): Parameters<Steps>) -> CallToolResult {
        self.on_main(move |cx| {
            let mut redone = Vec::new();
            for _ in 0..p.steps.unwrap_or(1) {
                let label = cx.editor.redo_label();
                match cx.editor.redo() {
                    Ok(true) => redone.extend(label),
                    Ok(false) => break,
                    Err(e) => return fail(e.to_string()),
                }
            }
            ok(json!({ "redone": redone }))
        })
        .await
    }

    #[tool(
        description = "A PNG of the current level (or an area of it) as the map is baked for export: floors, terrain, objects, liquids, paths and lights' glow. Walls, doors and notes are not drawn; list them instead."
    )]
    async fn screenshot(&self, Parameters(p): Parameters<Screenshot>) -> CallToolResult {
        // Only copying the map happens on the app's thread; the bake doesn't.
        self.on_main_then(
            |cx| {
                let scene = cx.editor.scene();
                (scene.clone(), AssetFacts::of(scene, cx.assets))
            },
            move |(scene, facts), ports| {
                let area = p.area.unwrap_or([0.0, 0.0, scene.size.x, scene.size.y]);
                let longest = area[2].max(area[3]).max(0.1);
                let ppc = f64::from(p.pixels_per_cell.unwrap_or(32))
                    .min(MAX_SIDE / longest)
                    .max(1.0) as u32;
                let options = BakeOptions {
                    pixels_per_cell: ppc,
                };
                let mut full = match bake(&scene, &facts, ports.images.as_ref(), options) {
                    Ok(b) => b.image,
                    Err(e) => return fail(e.to_string()),
                };
                let lit = p.lighting.unwrap_or(false);
                if lit {
                    lighting::light(&scene, &mut full, ppc);
                }
                if p.overlay.unwrap_or(true) {
                    overlay::draw(&scene, &mut full, ppc, !lit);
                }
                let image = crop(&full, area, ppc);
                match png::encode(&image) {
                    Ok(bytes) => CallToolResult::success(vec![
                        Content::image(png::base64(&bytes), "image/png"),
                        Content::text(format!(
                            "{}×{} px, {ppc} px per cell, top-left at cell ({}, {})",
                            image.width, image.height, area[0], area[1]
                        )),
                    ]),
                    Err(e) => fail(e),
                }
            },
        )
        .await
    }
    #[tool(
        description = "Add a level above the current one (e.g. an upper floor), or below it with below=true (a cellar), as high as the current one, and switch to it unless switch_to is false. Walls, lights and objects you add go on the current level. One undo step."
    )]
    async fn add_level(&self, Parameters(p): Parameters<AddLevel>) -> CallToolResult {
        self.on_main(move |cx| {
            let here = cx.editor.scene().level.id;
            cx.editor.begin_transaction("add level");
            // Adding a level switches to it.
            let add = if p.below.unwrap_or(false) {
                levels::add_level_below
            } else {
                levels::add_level
            };
            let result = add(cx.editor, cx.ids, p.name.trim()).and_then(|id| {
                if !p.switch_to.unwrap_or(true) {
                    levels::switch_level(cx.editor, here)?;
                }
                Ok(id)
            });
            finish(cx, result.map(|id| json!({ "id": id_text(id.0) })))
        })
        .await
    }

    #[tool(
        description = "Switch to another level by name; listing and editing tools work on the current level. Like in the app, a switch is an undo step."
    )]
    async fn switch_level(&self, Parameters(p): Parameters<SwitchLevel>) -> CallToolResult {
        self.on_main(move |cx| {
            let Some(id) = level_named(cx.editor.scene(), &p.name) else {
                return fail(format!("no level named {}", p.name));
            };
            cx.selection.clear();
            cx.selection.clear_element();
            match levels::switch_level(cx.editor, id) {
                Ok(()) => ok(json!({ "current_level": level_name(cx.editor.scene(), id) })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Cover a polygon or rectangle with a repeating floor texture (on the floor layer, under objects). One undo step."
    )]
    async fn add_fill(&self, Parameters(p): Parameters<AddFill>) -> CallToolResult {
        self.on_main(move |cx| {
            let Some(texture) = ContentHash::parse(&p.texture) else {
                return fail(format!("not an asset hash: {}", p.texture));
            };
            let polygon = match (p.polygon, p.rect) {
                (Some(points), _) if points.len() >= 3 => points_of(&points),
                (None, Some([x, y, w, h])) if w > 0.0 && h > 0.0 => {
                    rectangle(Rect::spanning(Point::new(x, y), Point::new(x + w, y + h)))
                }
                _ => return fail("give a polygon of at least three points or a rect with a size"),
            };
            let tint = match parse_color(p.color.as_deref()) {
                Ok(c) => c,
                Err(e) => return fail(e),
            };
            let scale = p.scale.unwrap_or(1.0);
            let layer = match p.layer.as_deref() {
                Some(name) => match layer_named(cx.editor.scene(), name) {
                    Some(id) => id,
                    None => return fail(format!("no layer named {name}")),
                },
                None => match layers::fill_layer(cx.editor.scene()) {
                    Some(id) => id,
                    None => return fail("the level has no layer"),
                },
            };
            match fills::add_fill_on(cx.editor, cx.ids, layer, texture, polygon, scale, tint) {
                Ok(id) => ok(json!({ "id": id_text(id.0) })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(description = "Draw a road or trail through points with a path texture. One undo step.")]
    async fn draw_path(&self, Parameters(p): Parameters<DrawPath>) -> CallToolResult {
        self.on_main(move |cx| {
            let Some(texture) = ContentHash::parse(&p.texture) else {
                return fail(format!("not an asset hash: {}", p.texture));
            };
            if p.points.len() < 2 {
                return fail("a path needs at least two points");
            }
            let width = p.width.unwrap_or(1.5);
            match paths::add_path(cx.editor, cx.ids, points_of(&p.points), width, texture) {
                Ok(id) => ok(json!({ "id": id_text(id.0) })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Put a terrain texture into a slot of the painted terrain (slot 1 is the base covering the whole map; get_map lists the slots); one past the last adds a slot (up to 32). Instead of a texture a slot can be a plain colour (color). remove=true removes a slot instead, its paint going to the base. One undo step."
    )]
    async fn set_terrain_slot(&self, Parameters(p): Parameters<SetTerrainSlot>) -> CallToolResult {
        self.on_main(move |cx| {
            let count = cx
                .editor
                .scene()
                .terrain
                .as_ref()
                .map_or(1, |t| t.slot_count()); // without terrain, setting a slot creates the base one
            if p.remove.unwrap_or(false) {
                if !(1..=count).contains(&p.slot) || count < 2 {
                    return fail(format!("there are {count} slots; the last one stays"));
                }
                return match terrain::remove_slot(cx.editor, p.slot - 1) {
                    Ok(()) => ok(json!({ "removed": p.slot, "slots": count - 1 })),
                    Err(e) => fail(e.to_string()),
                };
            }
            let max = (count + 1).min(MAX_SLOTS);
            if !(1..=max).contains(&p.slot) {
                return fail(format!("slot must be 1 to {max}"));
            }
            let result = match (p.texture.as_deref(), parse_color(p.color.as_deref())) {
                (Some(text), Ok(None)) => match ContentHash::parse(text) {
                    Some(texture) => terrain::set_slot(cx.editor, p.slot - 1, Some(texture)),
                    None => return fail(format!("not an asset hash: {text}")),
                },
                (None, Ok(Some(color))) => terrain::set_slot_color(cx.editor, p.slot - 1, color),
                (_, Err(e)) => return fail(e),
                _ => return fail("give a texture or a color, or remove=true"),
            };
            match result {
                Ok(()) => ok(json!({ "slot": p.slot })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Paint a terrain slot (from 1) with a soft brush along a stroke (fill the slot first with set_terrain_slot), or erase the terrain to transparency (erase=true). One undo step."
    )]
    async fn paint_terrain(&self, Parameters(p): Parameters<PaintTerrain>) -> CallToolResult {
        self.on_main(move |cx| {
            let erase = p.erase.unwrap_or(false);
            let count = cx
                .editor
                .scene()
                .terrain
                .as_ref()
                .map_or(1, |t| t.slot_count());
            if !erase && !(1..=count).contains(&p.slot) {
                return fail(format!("slot must be 1 to {count}"));
            }
            if p.points.is_empty() {
                return fail("give at least one point");
            }
            let radius = p.radius.unwrap_or(2.0).clamp(0.25, 16.0);
            let strength = p.strength.unwrap_or(0.35).clamp(0.05, 1.0);
            cx.editor.begin_transaction("paint terrain");
            let mut result = if erase {
                Ok(())
            } else {
                terrain::ensure_terrain(cx.editor)
            };
            for at in stroke(&points_of(&p.points), radius * 0.25) {
                if result.is_err() {
                    break;
                }
                let brush = Brush {
                    center: at,
                    radius,
                    slot: p.slot.saturating_sub(1).min(count - 1),
                    strength,
                    erase,
                };
                result = terrain::paint(cx.editor, brush);
            }
            finish(cx, result.map(|()| json!({ "painted": true })))
        })
        .await
    }

    #[tool(
        description = "Paint water, lava, swamp or acid with a soft brush along a stroke; erase=true removes liquid there (every kind, or only `kind` if given). One undo step."
    )]
    async fn paint_liquid(&self, Parameters(p): Parameters<PaintLiquid>) -> CallToolResult {
        self.on_main(move |cx| {
            let erase = p.erase.unwrap_or(false);
            let kind = match p.kind.as_deref() {
                // Erasing without a kind takes every liquid.
                None if erase => None,
                None | Some("water") => Some(FluidKind::Water),
                Some("lava") => Some(FluidKind::Lava),
                Some("swamp") => Some(FluidKind::Swamp),
                Some("acid") => Some(FluidKind::Acid),
                Some(other) => return fail(format!("unknown liquid {other}")),
            };
            if p.points.is_empty() {
                return fail("give at least one point");
            }
            let radius = p.radius.unwrap_or(2.0).clamp(0.25, 16.0);
            let spacing = (radius * 0.25).max(0.1);
            cx.editor.begin_transaction(if erase {
                "erase liquid"
            } else {
                "paint liquid"
            });
            let mut result = Ok(());
            match kind {
                Some(kind) => {
                    let mut field = FluidField::of_kind(cx.editor.scene(), &kind);
                    for at in stroke(&points_of(&p.points), spacing) {
                        let brush = LiquidBrush {
                            center: at,
                            radius,
                            kind: kind.clone(),
                            erase,
                        };
                        result = fluids::paint(cx.editor, cx.ids, &mut field, &brush);
                        if result.is_err() {
                            break;
                        }
                    }
                }
                None => {
                    let mut eraser = LiquidEraser::of(cx.editor.scene());
                    for at in stroke(&points_of(&p.points), spacing) {
                        result = fluids::erase(cx.editor, cx.ids, &mut eraser, at, radius);
                        if result.is_err() {
                            break;
                        }
                    }
                }
            }
            finish(
                cx,
                result.map(|()| json!({ "painted": !erase, "erased": erase })),
            )
        })
        .await
    }

    #[tool(
        description = "Add a keyed note (numbered marker) with title, read-aloud text and GM notes. One undo step."
    )]
    async fn add_note(&self, Parameters(p): Parameters<AddNote>) -> CallToolResult {
        self.on_main(move |cx| {
            cx.editor.begin_transaction("add note");
            let result =
                notes::place_note(cx.editor, cx.ids, Point::new(p.x, p.y)).and_then(|id| {
                    notes::edit_note(cx.editor, id, |n| {
                        set_note_texts(n, p.key, p.title, p.read_aloud, p.gm_notes);
                    })
                    .map(|()| id)
                });
            finish(cx, result.map(|id| json!({ "id": id_text(id.0) })))
        })
        .await
    }

    #[tool(description = "Change a note's key, title, texts or position. One undo step.")]
    async fn edit_note(&self, Parameters(p): Parameters<EditNote>) -> CallToolResult {
        self.on_main(move |cx| {
            let id = match parse_id(&p.id) {
                Ok(id) => NoteId(id),
                Err(e) => return fail(e),
            };
            let result = notes::edit_note(cx.editor, id, |n| {
                set_note_texts(n, p.key, p.title, p.read_aloud, p.gm_notes);
                if let Some([x, y]) = p.position {
                    n.position = Point::new(x, y);
                }
            });
            match result {
                Ok(()) => ok(json!({ "changed": p.id })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Add a portal: an entrance area on the current level leading to a target area on this level or (stairs) on target_level. One undo step."
    )]
    async fn add_portal(&self, Parameters(p): Parameters<AddPortal>) -> CallToolResult {
        self.on_main(move |cx| {
            let trigger = match parse_trigger(p.trigger.as_deref().unwrap_or("enter")) {
                Ok(t) => t,
                Err(e) => return fail(e),
            };
            let rect =
                |[x, y, w, h]: [f64; 4]| Rect::spanning(Point::new(x, y), Point::new(x + w, y + h));
            let here = cx.editor.scene().level.id;
            let there = match p.target_level.as_deref() {
                None => here,
                Some(name) => match level_named(cx.editor.scene(), name) {
                    Some(id) => id,
                    None => return fail(format!("no level named {name}")),
                },
            };
            cx.editor.begin_transaction("add portal");
            // The target lies on the level that is current when it's added.
            let result = levels::switch_level(cx.editor, there)
                .and_then(|()| {
                    portals::add_portal(
                        cx.editor,
                        cx.ids,
                        rect(p.entrance),
                        here,
                        p.target.map(rect),
                    )
                })
                .and_then(|id| {
                    levels::switch_level(cx.editor, here)?;
                    portals::edit_portal(cx.editor, id, |portal| {
                        portal.trigger = trigger;
                        if let Some(label) = p.label {
                            portal.label = label;
                        }
                    })?;
                    Ok(id)
                });
            finish(cx, result.map(|id| json!({ "id": id_text(id.0) })))
        })
        .await
    }

    #[tool(
        description = "Change a light: position, bright/dim radius (cells), colour, on/off. One undo step."
    )]
    async fn edit_light(&self, Parameters(p): Parameters<EditLight>) -> CallToolResult {
        self.on_main(move |cx| {
            let id = match parse_id(&p.id) {
                Ok(id) => LightId(id),
                Err(e) => return fail(e),
            };
            let color = match parse_color(p.color.as_deref()) {
                Ok(c) => c,
                Err(e) => return fail(e),
            };
            let result = lights::edit_light(cx.editor, id, |l| {
                if let Some([x, y]) = p.position {
                    l.position = Point::new(x, y);
                }
                if let Some(d) = p.dim {
                    l.dim = d.max(0.0);
                }
                if let Some(b) = p.bright {
                    l.bright = b.max(0.0);
                }
                l.bright = l.bright.min(l.dim);
                if let Some(c) = color {
                    l.color = c;
                }
                if let Some(on) = p.on {
                    l.on = on;
                }
            });
            match result {
                Ok(()) => ok(json!({ "changed": p.id })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(description = "Change a door's kind or width, or open/close it. One undo step.")]
    async fn edit_door(&self, Parameters(p): Parameters<EditDoor>) -> CallToolResult {
        self.on_main(move |cx| {
            let id = match parse_id(&p.id) {
                Ok(id) => DoorId(id),
                Err(e) => return fail(e),
            };
            let kind = match p.kind.as_deref().map(|k| door_kind(Some(k))).transpose() {
                Ok(k) => k,
                Err(e) => return fail(e),
            };
            cx.editor.begin_transaction("edit door");
            let mut result = doors::edit_door(cx.editor, id, |d| {
                if let Some(k) = kind {
                    d.kind = k;
                }
                if let Some(open) = p.open {
                    d.state = if open {
                        DoorState::Open
                    } else {
                        DoorState::Closed
                    };
                }
            });
            if let (Some(width), true) = (p.width, result.is_ok()) {
                result = doors::resize_door(cx.editor, id, width);
            }
            finish(cx, result.map(|()| json!({ "changed": p.id })))
        })
        .await
    }

    #[tool(
        description = "Delete walls, doors, lights, notes, paths, fills or portals by id. One undo step."
    )]
    async fn delete_elements(&self, Parameters(p): Parameters<DeleteElements>) -> CallToolResult {
        const KINDS: [&str; 7] = [
            "walls", "doors", "lights", "notes", "paths", "fills", "portals",
        ];
        if !KINDS.contains(&p.kind.as_str()) {
            return fail(format!("unknown kind {}: use {}", p.kind, KINDS.join(", ")));
        }
        self.on_main(move |cx| {
            let mut ids = Vec::new();
            for text in &p.ids {
                match parse_id(text) {
                    Ok(id) => ids.push(id),
                    Err(e) => return fail(e),
                }
            }
            cx.editor.begin_transaction("delete elements");
            let mut result = Ok(());
            for id in ids {
                result = match p.kind.as_str() {
                    "walls" => walls::remove_wall(cx.editor, WallId(id)),
                    "doors" => doors::remove_door(cx.editor, DoorId(id)),
                    "lights" => lights::remove_light(cx.editor, LightId(id)),
                    "notes" => notes::remove_note(cx.editor, NoteId(id)),
                    "paths" => paths::remove_path(cx.editor, PathId(id)),
                    "fills" => fills::remove_fill(cx.editor, FillId(id)),
                    "portals" => portals::remove_portal(cx.editor, PortalId(id)),
                    _ => unreachable!("checked above"),
                };
                if result.is_err() {
                    break;
                }
            }
            cx.selection.clear_element();
            finish(cx, result.map(|()| json!({ "deleted": p.ids.len() })))
        })
        .await
    }

    #[tool(
        description = "Select objects in the app (shows the user what you mean; empty list: select nothing)."
    )]
    async fn select_objects(&self, Parameters(p): Parameters<SelectObjects>) -> CallToolResult {
        self.on_main(move |cx| {
            let selection = match selection_of(cx.editor.scene(), &p.ids) {
                Ok(s) => s,
                Err(e) => return fail(e),
            };
            cx.selection.clear_element();
            cx.selection.set(selection.ids().iter().copied());
            ok(json!({ "selected": p.ids.len() }))
        })
        .await
    }
    #[tool(
        description = "Change the map: size in cells (keeps the top-left corner), grid kind and cell size, darkness (0 day … 1 night). One undo step."
    )]
    async fn set_map(&self, Parameters(p): Parameters<SetMap>) -> CallToolResult {
        self.on_main(move |cx| {
            let scene = cx.editor.scene();
            let size = Point::new(
                p.width.unwrap_or(scene.size.x),
                p.height.unwrap_or(scene.size.y),
            );
            if !(1.0..=MAX_MAP_CELLS).contains(&size.x) || !(1.0..=MAX_MAP_CELLS).contains(&size.y)
            {
                return fail(format!("width and height must be 1 to {MAX_MAP_CELLS}"));
            }
            let mut grid = scene.grid.clone();
            if let Some(kind) = p.grid.as_deref() {
                grid.kind = match kind {
                    "square" => GridKind::Square,
                    "hex_row" => GridKind::HexRow,
                    "hex_column" => GridKind::HexColumn,
                    "none" => GridKind::None,
                    other => return fail(format!("unknown grid {other}")),
                };
            }
            if let Some(cell) = p.cell_size {
                if cell.is_nan() || cell <= 0.0 {
                    return fail("cell_size must be above 0");
                }
                grid.cell_size = cell;
            }
            let (size_changed, grid_changed) = (size != scene.size, grid != scene.grid);
            cx.editor.begin_transaction("change map");
            let mut result = Ok(());
            if size_changed {
                result = cx.editor.execute(&ResizeMapCommand::to(size));
            }
            if grid_changed && result.is_ok() {
                result = cx.editor.execute(&SetGridCommand { grid });
            }
            if let (Some(darkness), true) = (p.darkness, result.is_ok()) {
                result = cx.editor.execute(&SetDarknessCommand { darkness });
            }
            finish(cx, result.map(|()| map_info(cx)))
        })
        .await
    }

    #[tool(
        description = "Scatter random copies of one or more assets (random turn, size and mirroring, kept apart) with a brush along a stroke, e.g. rocks, grass or debris. One undo step."
    )]
    async fn scatter_objects(&self, Parameters(p): Parameters<ScatterObjects>) -> CallToolResult {
        self.on_main(move |cx| {
            let layer = match object_layer(cx, p.layer.as_deref()) {
                Ok(l) => l,
                Err(e) => return fail(e),
            };
            let colors = p.colors.unwrap_or_default();
            let mut mix = Vec::new();
            for (i, text) in p.assets.iter().enumerate() {
                let Some(asset) = ContentHash::parse(text) else {
                    return fail(format!("not an asset hash: {text}"));
                };
                let color = match parse_color(colors.get(i).cloned().flatten().as_deref()) {
                    Ok(c) => c.or(cx.color),
                    Err(e) => return fail(e),
                };
                let look = appearance(cx, &asset, color);
                mix.push((asset, look));
            }
            if mix.is_empty() || p.points.is_empty() {
                return fail("give at least one asset and one point");
            }
            let radius = p.radius.unwrap_or(3.0).clamp(0.25, 32.0);
            let mut rng = Rng::new(p.seed.unwrap_or(1));
            cx.editor.begin_transaction("scatter");
            let mut placed = 0;
            let mut result = Ok(());
            for at in stroke(&points_of(&p.points), radius) {
                let brush = Scatter {
                    center: at,
                    radius,
                    density: p.density.unwrap_or(0.3).clamp(0.01, 4.0),
                    scale_jitter: p.scale_jitter.unwrap_or(0.15).clamp(0.0, 0.9),
                };
                match scatter(cx.editor, layer, cx.ids, cx.assets, &mix, brush, &mut rng) {
                    Ok(n) => placed += n,
                    Err(e) => {
                        result = Err(e);
                        break;
                    }
                }
            }
            finish(cx, result.map(|()| json!({ "placed": placed })))
        })
        .await
    }

    #[tool(
        description = "Rename a level, set its elevation and height (grid unit, e.g. ft; get_map lists them), remove its painted terrain so it is transparent where nothing else is drawn (upper levels: the ones below show through in VTTs), remove all its liquid, or remove the level (with what is only on it; the last level stays). One undo step."
    )]
    async fn edit_level(&self, Parameters(p): Parameters<EditLevel>) -> CallToolResult {
        self.on_main(move |cx| {
            let Some(id) = level_named(cx.editor.scene(), &p.name) else {
                return fail(format!("no level named {}", p.name));
            };
            if p.remove.unwrap_or(false) {
                cx.selection.clear();
                cx.selection.clear_element();
                return match levels::remove_level(cx.editor, id) {
                    Ok(()) => ok(json!({ "removed": p.name })),
                    Err(e) => fail(e.to_string()),
                };
            }
            let new_name = p
                .new_name
                .as_deref()
                .map(str::trim)
                .filter(|n| !n.is_empty());
            if new_name.is_none()
                && p.elevation.is_none()
                && p.height.is_none()
                && !p.remove_terrain.unwrap_or(false)
                && !p.remove_liquids.unwrap_or(false)
            {
                return fail(
                    "give new_name, elevation, height, remove_terrain, remove_liquids or remove",
                );
            }
            cx.editor.begin_transaction("edit level");
            let result = (|| {
                let mut out = Map::new();
                if p.elevation.is_some() || p.height.is_some() {
                    let info = cx
                        .editor
                        .scene()
                        .levels()
                        .into_iter()
                        .find(|l| l.id == id)
                        .cloned()
                        .ok_or(CommandError::UnknownLevel(id))?;
                    let elevation = p.elevation.unwrap_or(info.elevation);
                    let height = p.height.unwrap_or(info.height);
                    levels::set_level_heights(cx.editor, id, elevation, height)?;
                    out.insert("elevation".into(), json!(elevation));
                    out.insert("height".into(), json!(height));
                }
                if p.remove_terrain.unwrap_or(false) {
                    let had = levels::remove_terrain(cx.editor, id)?;
                    out.insert("terrain_removed".into(), json!(had));
                }
                if p.remove_liquids.unwrap_or(false) {
                    let had = levels::remove_liquids(cx.editor, id)?;
                    out.insert("liquids_removed".into(), json!(had));
                }
                if let Some(name) = new_name {
                    levels::rename_level(cx.editor, id, name)?;
                    out.insert("renamed".into(), json!(name));
                }
                Ok(Value::Object(out))
            })();
            finish(cx, result)
        })
        .await
    }

    #[tool(
        description = "Show or hide a layer (e.g. hide \"Overhead\" to see under roofs). One undo step."
    )]
    async fn set_layer(&self, Parameters(p): Parameters<SetLayer>) -> CallToolResult {
        self.on_main(move |cx| {
            let Some(mut layer) = cx
                .editor
                .scene()
                .layers
                .iter()
                .find(|l| l.name.eq_ignore_ascii_case(p.name.trim()))
                .cloned()
            else {
                return fail(format!("no layer named {}", p.name));
            };
            layer.visible = p.visible;
            match cx.editor.execute(&SetLayerCommand { layer }) {
                Ok(()) => ok(json!({ "visible": p.visible })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }
    #[tool(
        description = "Look at assets before using them: a small thumbnail per asset hash (at most 12), each after a line with its name."
    )]
    async fn preview_assets(&self, Parameters(p): Parameters<PreviewAssets>) -> CallToolResult {
        const MAX_ASSETS: usize = 12;
        if p.assets.is_empty() || p.assets.len() > MAX_ASSETS {
            return fail(format!("give 1 to {MAX_ASSETS} asset hashes"));
        }
        let mut hashes = Vec::new();
        for text in &p.assets {
            match ContentHash::parse(text) {
                Some(h) => hashes.push(h),
                None => return fail(format!("not an asset hash: {text}")),
            }
        }
        let side = p.size.unwrap_or(128).clamp(16, 256);
        // Names come from the app's library; decoding happens off its thread.
        self.on_main_then(
            move |cx| {
                hashes
                    .into_iter()
                    .map(|h| (format!("{} ({})", asset_name(cx, &h), h.as_str()), h))
                    .collect::<Vec<_>>()
            },
            move |named, ports| {
                let images = ports.images.as_ref();
                let content = named
                    .into_iter()
                    .flat_map(|(label, hash)| {
                        let encoded = images
                            .decode(&hash, side)
                            .map_err(|e| e.to_string())
                            .and_then(|i| png::encode(&i));
                        match encoded {
                            Ok(bytes) => vec![
                                Content::text(label),
                                Content::image(png::base64(&bytes), "image/png"),
                            ],
                            Err(e) => vec![Content::text(format!("{label}: no image ({e})"))],
                        }
                    })
                    .collect();
                CallToolResult::success(content)
            },
        )
        .await
    }
    #[tool(
        description = "What the asset library holds: categories, packs and tag sets (e.g. furniture, flora) with counts, optionally for some search words. Give tag_set to list that set's tags. Use it before search_assets to learn which words, categories, packs and tags exist."
    )]
    async fn asset_overview(&self, Parameters(p): Parameters<AssetOverview>) -> CallToolResult {
        self.on_main(move |cx| {
            let query = AssetQuery {
                text: p.query.unwrap_or_default(),
                category: p.category,
                ..AssetQuery::default()
            };
            let (facets, total) = match (cx.library.facets(&query), cx.library.count(&query)) {
                (Ok(f), Ok(n)) => (f, n),
                (Err(e), _) | (_, Err(e)) => return fail(e.to_string()),
            };
            if let Some(name) = p.tag_set {
                let Some(set) = facets
                    .tag_sets
                    .iter()
                    .find(|s| s.name.eq_ignore_ascii_case(name.trim()))
                else {
                    return fail(format!("no tag set named {name}"));
                };
                let mut tags: Vec<&FacetCount> = set.tags.iter().collect();
                tags.sort_by_key(|t| Reverse(t.count));
                let tags: Map<String, Value> = tags
                    .iter()
                    .map(|t| (t.value.clone(), json!(t.count)))
                    .collect();
                return ok(json!({ "tag_set": set.name, "tags": tags }));
            }
            let packs: Vec<Value> = facets
                .packs
                .iter()
                .map(|f| json!({ "id": f.value, "name": f.label, "count": f.count }))
                .collect();
            let categories: Map<String, Value> = facets
                .categories
                .iter()
                .map(|f| (f.value.clone(), json!(f.count)))
                .collect();
            let tag_sets: Map<String, Value> = facets
                .tag_sets
                .iter()
                .map(|set| (set.name.clone(), json!(set.count)))
                .collect();
            ok(json!({
                "assets": total,
                "categories": categories,
                "packs": packs,
                "tag_sets": tag_sets,
            }))
        })
        .await
    }
    #[tool(
        description = "Change a wall: new corner points (its doors move along), what it blocks, its texture and/or its thickness (cells; 0 = the texture's). One undo step."
    )]
    async fn edit_wall(&self, Parameters(p): Parameters<EditWall>) -> CallToolResult {
        self.on_main(move |cx| {
            let id = match parse_id(&p.id) {
                Ok(id) => WallId(id),
                Err(e) => return fail(e),
            };
            let blocks = match p.blocks.as_deref().map(parse_blocking).transpose() {
                Ok(b) => b,
                Err(e) => return fail(e),
            };
            if p.points.as_ref().is_some_and(|points| points.len() < 2) {
                return fail("a wall needs at least two points");
            }
            let style = match p.texture.as_deref() {
                None => None,
                Some("none") => Some(None),
                Some(t) => match ContentHash::parse(t) {
                    Some(h) => Some(Some(h)),
                    None => return fail(format!("not an asset hash: {t}")),
                },
            };
            cx.editor.begin_transaction("edit wall");
            let mut result = Ok(());
            if let Some(points) = &p.points {
                result = walls::reshape_wall(cx.editor, id, points_of(points));
            }
            if let (Some(blocks), true) = (blocks, result.is_ok()) {
                result = walls::set_blocking(cx.editor, id, blocks);
            }
            if let (Some(style), true) = (style, result.is_ok()) {
                result = walls::set_style(cx.editor, id, style);
            }
            if let (Some(t), true) = (p.thickness, result.is_ok()) {
                // 0 (or less): back to the texture's thickness.
                result = walls::set_thickness(cx.editor, id, Some(t).filter(|t| *t > 0.0));
            }
            finish(cx, result.map(|()| json!({ "changed": p.id })))
        })
        .await
    }

    #[tool(
        description = "Change a path: points, width, texture, smoothness, edge softness, loop. One undo step."
    )]
    async fn edit_path(&self, Parameters(p): Parameters<EditPath>) -> CallToolResult {
        self.on_main(move |cx| {
            let id = match parse_id(&p.id) {
                Ok(id) => PathId(id),
                Err(e) => return fail(e),
            };
            let texture = match p.texture.as_deref().map(|t| ContentHash::parse(t).ok_or(t)) {
                None => None,
                Some(Ok(t)) => Some(t),
                Some(Err(t)) => return fail(format!("not an asset hash: {t}")),
            };
            if p.points.as_ref().is_some_and(|points| points.len() < 2) {
                return fail("a path needs at least two points");
            }
            let result = paths::edit_path(cx.editor, id, |path| {
                if let Some(points) = &p.points {
                    path.points = points_of(points);
                }
                if let Some(width) = p.width {
                    path.width = width.max(0.1);
                }
                if let Some(texture) = texture {
                    path.texture = texture;
                }
                if let Some(smooth) = p.smooth {
                    path.smooth = smooth;
                }
                if let Some(fade) = p.fade {
                    path.fade = fade.clamp(0.0, 1.0);
                }
                if let Some(closed) = p.closed {
                    path.closed = closed;
                }
            });
            match result {
                Ok(()) => ok(json!({ "changed": p.id })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Change a floor fill: outline (polygon or rect), texture, scale, tint. One undo step."
    )]
    async fn edit_fill(&self, Parameters(p): Parameters<EditFill>) -> CallToolResult {
        self.on_main(move |cx| {
            let id = match parse_id(&p.id) {
                Ok(id) => FillId(id),
                Err(e) => return fail(e),
            };
            let polygon = match (&p.polygon, p.rect) {
                (Some(points), _) if points.len() >= 3 => Some(points_of(points)),
                (Some(_), _) => return fail("a fill needs at least three points"),
                (None, Some([x, y, w, h])) if w > 0.0 && h > 0.0 => Some(rectangle(
                    Rect::spanning(Point::new(x, y), Point::new(x + w, y + h)),
                )),
                (None, Some(_)) => return fail("the rect needs a size"),
                (None, None) => None,
            };
            let texture = match p.texture.as_deref().map(|t| ContentHash::parse(t).ok_or(t)) {
                None => None,
                Some(Ok(t)) => Some(t),
                Some(Err(t)) => return fail(format!("not an asset hash: {t}")),
            };
            // `Some(None)` removes the tint.
            let tint = match p.color.as_deref() {
                None => None,
                Some("none") => Some(None),
                Some(c) => match parse_color(Some(c)) {
                    Ok(c) => Some(c),
                    Err(e) => return fail(e),
                },
            };
            let result = fills::edit_fill(cx.editor, id, |f| {
                if let Some(polygon) = polygon {
                    f.polygon = polygon;
                }
                if let Some(texture) = texture {
                    f.texture = texture;
                }
                if let Some(scale) = p.scale {
                    f.scale = scale.max(0.01);
                }
                if let Some(tint) = tint {
                    f.tint = tint;
                }
            });
            match result {
                Ok(()) => ok(json!({ "changed": p.id })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Change a portal: name, trigger, entrance or target area, unlink it, one-way or both ways, on or off. One undo step."
    )]
    async fn edit_portal(&self, Parameters(p): Parameters<EditPortal>) -> CallToolResult {
        self.on_main(move |cx| {
            let id = match parse_id(&p.id) {
                Ok(id) => PortalId(id),
                Err(e) => return fail(e),
            };
            let trigger = match p.trigger.as_deref().map(parse_trigger).transpose() {
                Ok(t) => t,
                Err(e) => return fail(e),
            };
            let rect =
                |[x, y, w, h]: [f64; 4]| Rect::spanning(Point::new(x, y), Point::new(x + w, y + h));
            let here = cx.editor.scene().level.id;
            let ids = &mut *cx.ids;
            let result = portals::edit_portal(cx.editor, id, |portal| {
                if let Some(label) = p.label {
                    portal.label = label;
                }
                if let Some(trigger) = trigger {
                    portal.trigger = trigger;
                }
                if let Some(entrance) = p.entrance {
                    portal.anchor.rect = rect(entrance);
                }
                if p.unlink == Some(true) {
                    portal.target = Target::None;
                } else if let Some(target) = p.target {
                    match &mut portal.target {
                        Target::Here(anchor) => anchor.rect = rect(target),
                        _ => {
                            let on_other_level = !portal.levels.contains(&here);
                            portal.target = Target::Here(Anchor {
                                id: AnchorId(ids.next_id()),
                                rect: rect(target),
                                facing: 0.0,
                                level: on_other_level.then_some(here),
                            });
                        }
                    }
                }
                if let Some(both) = p.bidirectional {
                    portal.bidirectional = both;
                }
                if let Some(active) = p.active {
                    portal.active = active;
                }
            });
            match result {
                Ok(()) => ok(json!({ "changed": p.id })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "The saved prefabs (groups of objects and lights from the Stamp tool) by name and key."
    )]
    async fn list_prefabs(&self) -> CallToolResult {
        let ports = self.ports.clone();
        task::spawn_blocking(move || match ports.prefabs.list() {
            Ok(list) => ok(json!(
                list.iter()
                    .map(|p| json!({ "name": p.name, "key": p.key }))
                    .collect::<Vec<_>>()
            )),
            Err(e) => fail(e.to_string()),
        })
        .await
        .unwrap_or_else(|e| fail(e.to_string()))
    }

    #[tool(
        description = "Place a copy of a saved prefab centred at a point, turned by a rotation. One undo step."
    )]
    async fn stamp_prefab(&self, Parameters(p): Parameters<StampPrefab>) -> CallToolResult {
        let ports = self.ports.clone();
        let wanted = p.prefab.clone();
        let loaded = task::spawn_blocking(move || {
            let list = ports.prefabs.list().map_err(|e| e.to_string())?;
            let key = list
                .iter()
                .find(|i| i.key == wanted)
                .or_else(|| {
                    list.iter()
                        .find(|i| i.name.eq_ignore_ascii_case(wanted.trim()))
                })
                .map(|i| i.key.clone())
                .ok_or_else(|| format!("no prefab named {wanted}"))?;
            ports.prefabs.load(&key).map_err(|e| e.to_string())
        })
        .await
        .unwrap_or_else(|e| Err(e.to_string()));
        let prefab = match loaded {
            Ok(prefab) => prefab,
            Err(e) => return fail(e),
        };
        self.on_main(move |cx| {
            let layer = match object_layer(cx, p.layer.as_deref()) {
                Ok(l) => l,
                Err(e) => return fail(e),
            };
            let at = Point::new(p.x, p.y);
            let rotation = p.rotation.unwrap_or(0.0);
            match prefabs::stamp(cx.editor, layer, cx.ids, &prefab, at, rotation) {
                Ok(placed) => ok(json!({
                    "objects": placed.iter().map(|id| id_text(id.0)).collect::<Vec<_>>(),
                })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Save objects (and lights to carry along) as a prefab the user can stamp in the app."
    )]
    async fn save_prefab(&self, Parameters(p): Parameters<SavePrefab>) -> CallToolResult {
        let name = p.name.trim().to_string();
        if name.is_empty() {
            return fail("give the prefab a name");
        }
        let mut lights = Vec::new();
        for text in p.lights.iter().flatten() {
            match parse_id(text) {
                Ok(id) => lights.push(LightId(id)),
                Err(e) => return fail(e),
            }
        }
        // Copying happens on the app's thread, writing the file doesn't.
        self.on_main_then(
            move |cx| {
                let selection = selection_of(cx.editor.scene(), &p.objects)?;
                prefabs::capture(cx.editor.scene(), &selection, &lights, &name, cx.ids)
                    .ok_or_else(|| "give at least one object".to_string())
            },
            |captured, ports| match captured.and_then(|prefab| {
                let key = ports.prefabs.save(&prefab).map_err(|e| e.to_string())?;
                Ok((key, prefab.name))
            }) {
                Ok((key, name)) => ok(json!({ "key": key, "name": name })),
                Err(e) => fail(e),
            },
        )
        .await
    }

    #[tool(
        description = "Save the map to its file, or to a new .slothmap file (absolute path). Never replaces another existing file unless overwrite is true; ask the user first."
    )]
    async fn save_map(&self, Parameters(p): Parameters<SaveMap>) -> CallToolResult {
        let path = match p
            .path
            .as_deref()
            .map(|t| map_file(t, "slothmap"))
            .transpose()
        {
            Ok(path) => path,
            Err(e) => return fail(e),
        };
        self.on_documents(move |d| {
            let current = d.state().path;
            if let Some(path) = &path
                && path.exists()
                && current.as_deref() != Some(path.as_path())
                && !p.overwrite.unwrap_or(false)
            {
                return fail(format!(
                    "{} exists; ask the user, then pass overwrite: true",
                    path.display()
                ));
            }
            if path.is_none() && current.is_none() {
                return fail("the map has no file yet: give a path ending in .slothmap");
            }
            match d.save(path.as_deref()) {
                Ok(saved) => ok(json!({ "saved": saved })),
                Err(e) => fail(e),
            }
        })
        .await
    }

    #[tool(
        description = "Open a map file (absolute path; .slothmap or another tool's map the app imports, e.g. .dungeondraft_map) in place of the open one. With unsaved changes it refuses unless discard_changes is true; ask the user first."
    )]
    async fn open_map(&self, Parameters(p): Parameters<OpenMap>) -> CallToolResult {
        let path = PathBuf::from(&p.path);
        if !path.is_absolute() || !path.is_file() {
            return fail(format!("no file at {} (give an absolute path)", p.path));
        }
        self.on_documents(move |d| {
            if let Err(e) = may_drop(d.state(), p.discard_changes) {
                return fail(e);
            }
            match d.open(&path) {
                Ok(status) => ok(json!({ "opened": path, "status": status })),
                Err(e) => fail(e),
            }
        })
        .await
    }

    #[tool(
        description = "Start a new, empty map of width × height cells in place of the open one. With unsaved changes it refuses unless discard_changes is true; ask the user first."
    )]
    async fn new_map(&self, Parameters(p): Parameters<NewMap>) -> CallToolResult {
        if !(1.0..=MAX_MAP_CELLS).contains(&p.width) || !(1.0..=MAX_MAP_CELLS).contains(&p.height) {
            return fail(format!("width and height must be 1 to {MAX_MAP_CELLS}"));
        }
        self.on_documents(move |d| {
            if let Err(e) = may_drop(d.state(), p.discard_changes) {
                return fail(e);
            }
            match d.new_map(Point::new(p.width, p.height)) {
                Ok(()) => ok(json!({ "size_cells": [p.width, p.height] })),
                Err(e) => fail(e),
            }
        })
        .await
    }

    #[tool(
        description = "Export the map for a VTT or as an image (absolute path; the extension picks the format, e.g. .dd2vtt for Universal VTT/Roll20). Everything goes into a folder named like the file next to it (exports/village.json → exports/village/village.json; not nested again inside such a folder); levels go to one file each where the format needs it. The result lists the files written. Never replaces an existing file unless overwrite is true; ask the user first."
    )]
    async fn export_map(&self, Parameters(p): Parameters<ExportMap>) -> CallToolResult {
        let formats: Vec<String> = self
            .ports
            .exporters
            .iter()
            .map(|e| format!("{} (.{})", e.name(), e.extension()))
            .collect();
        let path = PathBuf::from(&p.path);
        let extension = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_lowercase);
        let Some(exporter) = self
            .ports
            .exporters
            .iter()
            .find(|e| extension.as_deref() == Some(e.extension()))
            .cloned()
        else {
            return fail(format!(
                "use one of these extensions: {}",
                formats.join(", ")
            ));
        };
        if !path.is_absolute() {
            return fail("give an absolute path");
        }
        // Each export gets a folder of its own (with all its images).
        let path = export_path(&path);
        if path.exists() && !p.overwrite.unwrap_or(false) {
            return fail(format!(
                "{} exists; ask the user, then pass overwrite: true",
                path.display()
            ));
        }
        let ppc = p.pixels_per_cell.unwrap_or(100).clamp(10, 256);
        self.on_main_then(
            |cx| {
                let scene = cx.editor.scene();
                (scene.clone(), AssetFacts::of(scene, cx.assets))
            },
            move |(scene, facts), ports| {
                let options = BakeOptions {
                    pixels_per_cell: ppc,
                };
                let bake = if exporter.split_overhead() {
                    bake_levels_split
                } else {
                    bake_levels
                };
                let levels = match bake(&scene, &facts, ports.images.as_ref(), options) {
                    Ok(levels) => levels,
                    Err(e) => return fail(e.to_string()),
                };
                let started = SystemTime::now();
                if let Some(dir) = path.parent()
                    && let Err(e) = std::fs::create_dir_all(dir)
                {
                    return fail(format!("could not create {}: {e}", dir.display()));
                }
                if let Err(e) = exporter.export(&scene, &levels, &path) {
                    return fail(e.to_string());
                }
                let files = written_since(&path, started);
                let mut missing: Vec<&str> = levels
                    .iter()
                    .flat_map(|l| l.baked.missing.iter().map(ContentHash::as_str))
                    .collect();
                missing.sort_unstable();
                missing.dedup();
                ok(json!({
                    "format": exporter.name(),
                    "pixels_per_cell": ppc,
                    "files": files,
                    "missing_assets": missing,
                }))
            },
        )
        .await
    }
    #[tool(
        description = "Add a layer (layers are drawn bottom to top; any layer holds objects and floor fills). One undo step."
    )]
    async fn add_layer(&self, Parameters(p): Parameters<AddLayer>) -> CallToolResult {
        self.on_main(move |cx| {
            let kind = match layer_kind(p.kind.as_deref().unwrap_or("objects")) {
                Ok(k) => k,
                Err(e) => return fail(e),
            };
            let above = match p.above.as_deref() {
                Some(name) => match layer_named(cx.editor.scene(), name) {
                    Some(id) => Some(id),
                    None => return fail(format!("no layer named {name}")),
                },
                None => None,
            };
            match layers::add_layer(cx.editor, cx.ids, p.name.trim(), kind, above) {
                Ok(_) => ok(json!({ "layers": layer_names(cx.editor.scene()) })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Change a layer: rename it, set its role, show or hide it, set its opacity, move it up or down, or remove it (its content moves to the layer below). One undo step."
    )]
    async fn edit_layer(&self, Parameters(p): Parameters<EditLayer>) -> CallToolResult {
        self.on_main(move |cx| {
            let Some(id) = layer_named(cx.editor.scene(), &p.name) else {
                return fail(format!("no layer named {}", p.name));
            };
            if p.remove == Some(true) {
                return match layers::remove_layer(cx.editor, id) {
                    Ok(_) => ok(json!({ "layers": layer_names(cx.editor.scene()) })),
                    Err(e) => fail(e.to_string()),
                };
            }
            let kind = match p.kind.as_deref().map(layer_kind).transpose() {
                Ok(k) => k,
                Err(e) => return fail(e),
            };
            cx.editor.begin_transaction("edit layer");
            let mut result = layers::edit_layer(cx.editor, id, |l| {
                if let Some(name) = p
                    .new_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|n| !n.is_empty())
                {
                    l.name = name.to_string();
                }
                if let Some(kind) = kind {
                    l.kind = kind;
                }
                if let Some(visible) = p.visible {
                    l.visible = visible;
                }
                if let Some(opacity) = p.opacity {
                    l.opacity = opacity;
                }
            });
            if let (Some(steps), true) = (p.move_by, result.is_ok()) {
                result = layers::move_layer(cx.editor, id, steps).map(|_| ());
            }
            let names = layer_names(cx.editor.scene());
            finish(cx, result.map(|()| json!({ "layers": names })))
        })
        .await
    }

    #[tool(
        description = "Move objects and/or floor fills onto a layer, keeping their order. One undo step."
    )]
    async fn move_to_layer(&self, Parameters(p): Parameters<MoveToLayer>) -> CallToolResult {
        self.on_main(move |cx| {
            let Some(layer) = layer_named(cx.editor.scene(), &p.layer) else {
                return fail(format!("no layer named {}", p.layer));
            };
            let objects = match selection_of(cx.editor.scene(), &p.objects.unwrap_or_default()) {
                Ok(s) => s.ids().to_vec(),
                Err(e) => return fail(e),
            };
            let mut fills = Vec::new();
            for text in p.fills.iter().flatten() {
                match parse_id(text) {
                    Ok(id) => fills.push(FillId(id)),
                    Err(e) => return fail(e),
                }
            }
            match layers::move_to_layer(cx.editor, &objects, &fills, layer) {
                Ok(n) => ok(json!({ "moved": n })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Move objects, floor fills, paths, walls (with their doors) and lights from the current level to another one, keeping ids, positions and layers (a missing layer is added there). The current level stays. One undo step."
    )]
    async fn move_to_level(&self, Parameters(p): Parameters<MoveToLevel>) -> CallToolResult {
        self.on_main(move |cx| {
            let Some(to) = level_named(cx.editor.scene(), &p.level) else {
                return fail(format!("no level named {}", p.level));
            };
            let objects = match selection_of(cx.editor.scene(), &p.objects.unwrap_or_default()) {
                Ok(s) => s.ids().to_vec(),
                Err(e) => return fail(e),
            };
            let ids = |texts: Option<Vec<String>>| -> Result<Vec<u128>, String> {
                texts.iter().flatten().map(|t| parse_id(t)).collect()
            };
            let what = match (|| {
                Ok::<_, String>(levels::Moving {
                    objects,
                    fills: ids(p.fills)?.into_iter().map(FillId).collect(),
                    paths: ids(p.paths)?.into_iter().map(PathId).collect(),
                    walls: ids(p.walls)?.into_iter().map(WallId).collect(),
                    lights: ids(p.lights)?.into_iter().map(LightId).collect(),
                })
            })() {
                Ok(what) => what,
                Err(e) => return fail(e),
            };
            // Moved elements are on the other level now.
            cx.selection.clear();
            cx.selection.clear_element();
            match levels::move_to_level(cx.editor, cx.ids, &what, to) {
                Ok(n) => ok(json!({ "moved": n, "level": level_name(cx.editor.scene(), to) })),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }
}

/// The pixels of `area` (cells) of a bake at `ppc` pixels per cell.
fn crop(image: &DecodedImage, area: [f64; 4], ppc: u32) -> DecodedImage {
    let px = |v: f64, max: u32| ((v * f64::from(ppc)).round().max(0.0) as u32).min(max);
    let (x0, y0) = (px(area[0], image.width), px(area[1], image.height));
    let (x1, y1) = (
        px(area[0] + area[2], image.width),
        px(area[1] + area[3], image.height),
    );
    let (w, h) = (x1.saturating_sub(x0).max(1), y1.saturating_sub(y0).max(1));
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in y0..(y0 + h).min(image.height) {
        let start = ((y * image.width + x0) * 4) as usize;
        let end = start + ((w.min(image.width - x0)) * 4) as usize;
        rgba.extend_from_slice(&image.rgba[start..end]);
    }
    let w = w.min(image.width - x0);
    let h = (rgba.len() / 4) as u32 / w.max(1);
    DecodedImage {
        width: w,
        height: h,
        rgba,
    }
}

#[tool_handler]
impl ServerHandler for MapSlothMcp {
    fn get_info(&self) -> ServerConfig {
        server_info()
    }
}

/// Who the server is and how to use it (shared with the stdio bridge).
pub fn server_info() -> ServerConfig {
    ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
        .with_server_info(Implementation::new("mapsloth", env!("CARGO_PKG_VERSION")))
        .with_instructions(
            "MapSloth battlemap editor. Coordinates are grid cells (x right, y down, origin top-left). \
             Start with get_map; find assets with search_assets and place them by hash. Every edit \
             is one undo step in the app and shows live; the user may edit at the same time, so \
             read the map again before relying on earlier answers. Use screenshot to look at the result. \
             Save, open, start or export maps only when the user asks, and never pass discard_changes \
             or overwrite without asking the user first.",
        )
}

#[cfg(test)]
pub(crate) mod tests {
    use std::{
        collections::HashMap,
        path::Path,
        sync::{Mutex, mpsc},
        thread,
    };

    use mapsloth_application::{
        bake::LevelBake,
        document::{Document, new_scene, new_scene_of},
        ports::{
            AssetError, AssetFacets, AssetImages, AssetLibrary, AssetLookup, AssetSummary,
            ImportReport, NoAssets, PackInfo, PrefabInfo, PrefabStore, RepositoryError,
            SceneRepository, SequentialIdGenerator, TagSet,
        },
    };
    use mapsloth_plugin_api::{ExportError, Exporter, HostJob};

    use super::*;

    fn hash() -> ContentHash {
        ContentHash::parse(&format!("sha256-{}", "a".repeat(64))).unwrap()
    }

    /// One asset, "Barrel".
    struct OneAssetLibrary;

    impl AssetLibrary for OneAssetLibrary {
        fn import(
            &mut self,
            _: &Path,
            _: &mut dyn FnMut(usize, usize),
        ) -> Result<ImportReport, AssetError> {
            unimplemented!()
        }
        fn packs(&self) -> Result<Vec<PackInfo>, AssetError> {
            Ok(Vec::new())
        }
        fn denies_third_party(&self, _: &Path) -> Result<Option<String>, AssetError> {
            Ok(None)
        }
        fn search(&self, _: &AssetQuery) -> Result<Vec<AssetSummary>, AssetError> {
            Ok(self.asset(&hash())?.into_iter().collect())
        }
        fn count(&self, _: &AssetQuery) -> Result<usize, AssetError> {
            Ok(1)
        }
        fn facets(&self, _: &AssetQuery) -> Result<AssetFacets, AssetError> {
            let count = |value: &str, n| FacetCount {
                value: value.into(),
                label: value.into(),
                count: n,
            };
            Ok(AssetFacets {
                categories: vec![count("objects", 1)],
                tag_sets: vec![TagSet {
                    name: "Furniture".into(),
                    count: 1,
                    tags: vec![count("Barrels", 1), count("Tables", 0)],
                }],
                ..AssetFacets::default()
            })
        }
        fn asset(&self, h: &ContentHash) -> Result<Option<AssetSummary>, AssetError> {
            Ok(Some(AssetSummary {
                hash: h.clone(),
                name: "Barrel".into(),
                category: "objects".into(),
                pack: "test".into(),
                width: 256,
                height: 256,
                colorable: false,
                wall_mounted: false,
                tintable: false,
            }))
        }
        fn find(&self, _: &str, _: &str) -> Result<Option<ContentHash>, AssetError> {
            Ok(None)
        }
        fn read(&self, _: &ContentHash) -> Result<Vec<u8>, AssetError> {
            unimplemented!()
        }
    }

    /// A wall-mounted asset (1 × 0.5 cells); everything else is a placeholder.
    fn sconce() -> ContentHash {
        ContentHash::parse(&format!("sha256-{}", "b".repeat(64))).unwrap()
    }

    struct Lookup;

    impl AssetLookup for Lookup {
        fn base_size(&self, hash: &ContentHash) -> Point {
            if *hash == sconce() {
                Point::new(1.0, 0.5)
            } else {
                NoAssets.base_size(hash)
            }
        }
        fn texture(&self, _: &ContentHash) -> Option<Arc<DecodedImage>> {
            None
        }
        fn colorable(&self, _: &ContentHash) -> bool {
            false
        }
        fn wall_mounted(&self, hash: &ContentHash) -> bool {
            *hash == sconce()
        }
    }

    /// Every asset is a grey square.
    pub(crate) struct Grey;

    impl AssetImages for Grey {
        fn decode(&self, _: &ContentHash, _: u32) -> Result<DecodedImage, AssetError> {
            Ok(DecodedImage {
                width: 4,
                height: 4,
                rgba: vec![128; 64],
            })
        }
    }

    /// Tools on a new map owned by a stand-in for the app's main thread.
    fn tools() -> MapSlothMcp {
        MapSlothMcp::new(fake_host(), Arc::new(test_ports()))
    }

    /// Grey images, prefabs in memory, one exporter writing `.txt` files.
    pub(crate) fn test_ports() -> Ports {
        Ports {
            images: Arc::new(Grey),
            prefabs: Box::new(Prefabs::default()),
            exporters: vec![Arc::new(TextExporter)],
        }
    }

    /// Scenes in memory; saving also leaves an empty file, so checks for
    /// existing files see it.
    #[derive(Default)]
    struct MemorySceneRepository(Mutex<HashMap<PathBuf, Scene>>);

    impl SceneRepository for MemorySceneRepository {
        fn load(&self, path: &Path) -> Result<Scene, RepositoryError> {
            self.0
                .lock()
                .unwrap()
                .get(path)
                .cloned()
                .ok_or(RepositoryError::NotFound)
        }
        fn save(&self, scene: &Scene, path: &Path) -> Result<(), RepositoryError> {
            std::fs::write(path, b"").map_err(|e| RepositoryError::Io(e.to_string()))?;
            self.0
                .lock()
                .unwrap()
                .insert(path.to_path_buf(), scene.clone());
            Ok(())
        }
    }

    #[derive(Default)]
    struct Prefabs(Mutex<Vec<(String, Scene)>>);

    impl PrefabStore for Prefabs {
        fn save(&self, prefab: &Scene) -> Result<String, RepositoryError> {
            let mut all = self.0.lock().unwrap();
            let key = format!("p{}", all.len());
            all.push((key.clone(), prefab.clone()));
            Ok(key)
        }
        fn list(&self) -> Result<Vec<PrefabInfo>, RepositoryError> {
            Ok(self
                .0
                .lock()
                .unwrap()
                .iter()
                .map(|(key, s)| PrefabInfo {
                    key: key.clone(),
                    name: s.name.clone(),
                })
                .collect())
        }
        fn load(&self, key: &str) -> Result<Scene, RepositoryError> {
            let all = self.0.lock().unwrap();
            let found = all.iter().find(|(k, _)| k == key);
            found
                .map(|(_, s)| s.clone())
                .ok_or(RepositoryError::NotFound)
        }
        fn remove(&self, _: &str) -> Result<(), RepositoryError> {
            unimplemented!()
        }
    }

    /// Writes how many levels it got.
    struct TextExporter;

    impl Exporter for TextExporter {
        fn name(&self) -> &str {
            "Text"
        }
        fn extension(&self) -> &str {
            "txt"
        }
        fn export(&self, _: &Scene, levels: &[LevelBake], path: &Path) -> Result<(), ExportError> {
            std::fs::write(path, levels.len().to_string())
                .map_err(|e| ExportError::Io(e.to_string()))
        }
    }

    /// The file actions of the stand-in app.
    struct Files<'a> {
        document: &'a mut Document,
        repository: &'a MemorySceneRepository,
        ids: &'a mut SequentialIdGenerator,
    }

    impl Documents for Files<'_> {
        fn state(&self) -> DocumentState {
            DocumentState {
                path: self.document.path().map(Path::to_path_buf),
                title: self.document.title(),
                dirty: self.document.is_dirty(),
            }
        }
        fn save(&mut self, path: Option<&Path>) -> Result<PathBuf, String> {
            match path {
                Some(p) => self
                    .document
                    .save_as(self.repository, p)
                    .map_err(|e| e.to_string())?,
                None => self
                    .document
                    .save(self.repository)
                    .map_err(|_| "no path".to_string())?,
            }
            Ok(self.document.path().unwrap().to_path_buf())
        }
        fn open(&mut self, path: &Path) -> Result<String, String> {
            *self.document = Document::open(self.repository, path).map_err(|e| e.to_string())?;
            Ok("opened".into())
        }
        fn new_map(&mut self, size: Point) -> Result<(), String> {
            *self.document = Document::new(new_scene_of(self.ids, size));
            Ok(())
        }
    }

    /// A host for a new map owned by a stand-in for the app's main thread.
    pub(crate) fn fake_host() -> Host {
        let (tx, rx) = mpsc::channel::<HostJob>();
        thread::spawn(move || {
            let mut ids = SequentialIdGenerator::default();
            let mut document = Document::new(new_scene(&mut ids));
            let repository = MemorySceneRepository::default();
            let mut selection = Selection::default();
            let mut status = String::new();
            for job in rx {
                match job {
                    HostJob::Map(job) => {
                        let target_layer = document.object_layer().ok();
                        let mut cx = HostContext {
                            editor: document.editor_mut(),
                            selection: &mut selection,
                            ids: &mut ids,
                            library: &OneAssetLibrary,
                            assets: &Lookup,
                            images: &Grey,
                            target_layer,
                            color: None,
                            status: &mut status,
                        };
                        job(&mut cx);
                    }
                    HostJob::Document(job) => job(&mut Files {
                        document: &mut document,
                        repository: &repository,
                        ids: &mut ids,
                    }),
                }
            }
        });
        Host::new(move |job| tx.send(job).is_ok())
    }

    fn json_of(result: &CallToolResult) -> Value {
        assert_ne!(result.is_error, Some(true), "{result:?}");
        let text = &result.content[0].as_text().expect("text").text;
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn every_tool_is_registered() {
        let mut names: Vec<String> = MapSlothMcp::tool_router()
            .list_all()
            .into_iter()
            .map(|t| t.name.to_string())
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                "add_door",
                "add_fill",
                "add_layer",
                "add_level",
                "add_light",
                "add_note",
                "add_portal",
                "asset_overview",
                "break_object",
                "delete_elements",
                "delete_objects",
                "draw_path",
                "draw_wall",
                "edit_door",
                "edit_fill",
                "edit_layer",
                "edit_level",
                "edit_light",
                "edit_note",
                "edit_path",
                "edit_portal",
                "edit_wall",
                "export_map",
                "get_map",
                "list_elements",
                "list_objects",
                "list_prefabs",
                "move_to_layer",
                "move_to_level",
                "new_map",
                "open_map",
                "paint_liquid",
                "paint_terrain",
                "place_object",
                "preview_assets",
                "recolor_objects",
                "redo",
                "save_map",
                "save_prefab",
                "scatter_objects",
                "screenshot",
                "search_assets",
                "select_objects",
                "set_layer",
                "set_map",
                "set_terrain_slot",
                "stamp_prefab",
                "switch_level",
                "transform_objects",
                "undo",
            ]
        );
    }

    #[tokio::test]
    async fn objects_are_placed_moved_and_undone() {
        let t = tools();
        let found = json_of(
            &t.search_assets(Parameters(SearchAssets {
                query: "barrel".into(),
                category: None,
                pack: None,
                tags: None,
                offset: None,
                limit: None,
            }))
            .await,
        );
        let asset = found[0]["hash"].as_str().unwrap().to_string();
        let placed = json_of(
            &t.place_object(Parameters(PlaceObject {
                asset,
                x: 3.5,
                y: 4.5,
                rotation: Some(90.0),
                scale: None,
                color: None,
                layer: None,
                on_wall: None,
            }))
            .await,
        );
        let id = placed["id"].as_str().unwrap().to_string();
        json_of(
            &t.transform_objects(Parameters(TransformObjects {
                ids: vec![id.clone()],
                dx: Some(2.0),
                dy: None,
                rotation: None,
                scale: Some(2.0),
            }))
            .await,
        );
        let listed = json_of(
            &t.list_objects(Parameters(ListObjects {
                offset: None,
                limit: None,
            }))
            .await,
        );
        assert_eq!(listed["objects"][0]["id"], id.as_str());
        assert_eq!(listed["objects"][0]["x"], 5.5);
        assert_eq!(listed["objects"][0]["rotation"], 90.0);
        assert_eq!(listed["objects"][0]["name"], "Barrel");
        let undone = json_of(&t.undo(Parameters(Steps { steps: Some(2) })).await);
        assert_eq!(undone["undone"].as_array().unwrap().len(), 2);
        let map = json_of(&t.get_map().await);
        assert_eq!(map["current_level"]["objects"], 0);
    }

    #[tokio::test]
    async fn a_room_gets_a_door_and_a_light() {
        let t = tools();
        json_of(
            &t.draw_wall(Parameters(DrawWall {
                points: vec![[2.0, 2.0], [8.0, 2.0], [8.0, 6.0], [2.0, 6.0]],
                closed: Some(true),
                blocks: None,
                texture: None,
                thickness: None,
            }))
            .await,
        );
        json_of(
            &t.add_door(Parameters(AddDoor {
                x: 5.0,
                y: 2.0,
                kind: Some("window".into()),
                width: None,
            }))
            .await,
        );
        json_of(
            &t.add_light(Parameters(AddLight {
                x: 5.0,
                y: 4.0,
                bright: Some(2.0),
                dim: Some(5.0),
                color: Some("#ffaa00".into()),
            }))
            .await,
        );
        let doors = json_of(
            &t.list_elements(Parameters(ListElements {
                kind: "doors".into(),
            }))
            .await,
        );
        assert_eq!(doors[0]["kind"], "window");
        let lights = json_of(
            &t.list_elements(Parameters(ListElements {
                kind: "lights".into(),
            }))
            .await,
        );
        assert_eq!(
            (lights[0]["bright"].as_f64(), lights[0]["dim"].as_f64()),
            (Some(2.0), Some(5.0))
        );
        assert_eq!(lights[0]["color"], "#ffaa00");
        let missed = t
            .add_door(Parameters(AddDoor {
                x: 15.0,
                y: 15.0,
                kind: None,
                width: None,
            }))
            .await;
        assert_eq!(missed.is_error, Some(true), "no wall there");
    }

    fn listed(t: &MapSlothMcp, kind: &str) -> impl Future<Output = Value> {
        let t = t.clone();
        let kind = kind.to_string();
        async move { json_of(&t.list_elements(Parameters(ListElements { kind })).await) }
    }

    #[tokio::test]
    async fn stairs_lead_to_the_upper_level() {
        let t = tools();
        json_of(
            &t.add_level(Parameters(AddLevel {
                name: "Upstairs".into(),
                below: None,
                switch_to: Some(false),
            }))
            .await,
        );
        let map = json_of(&t.get_map().await);
        assert_eq!(map["levels"].as_array().unwrap().len(), 2);
        assert_eq!(map["levels"][0]["current"], true, "still on the ground");
        let portal = json_of(
            &t.add_portal(Parameters(AddPortal {
                entrance: [4.0, 4.0, 1.0, 1.0],
                target: Some([4.0, 4.0, 1.0, 1.0]),
                target_level: Some("upstairs".into()),
                label: Some("Stairs".into()),
                trigger: Some("interact".into()),
            }))
            .await,
        );
        let portals = listed(&t, "portals").await;
        assert_eq!(portals[0]["id"], portal["id"]);
        assert_eq!(portals[0]["label"], "Stairs");
        assert_eq!(portals[0]["trigger"], "interact");
        assert_eq!(portals[0]["target"]["level"], "Upstairs");
        assert_eq!(portals[0]["entrance"], json!([4.0, 4.0, 1.0, 1.0]));
        // One undo step takes the whole portal back.
        json_of(&t.undo(Parameters(Steps { steps: None })).await);
        assert_eq!(listed(&t, "portals").await, json!([]));
        json_of(
            &t.switch_level(Parameters(SwitchLevel {
                name: "Upstairs".into(),
            }))
            .await,
        );
        let map = json_of(&t.get_map().await);
        assert_eq!(map["levels"][1]["current"], true);
        let missing = t
            .switch_level(Parameters(SwitchLevel {
                name: "Cellar".into(),
            }))
            .await;
        assert_eq!(missing.is_error, Some(true));
    }

    #[tokio::test]
    async fn a_cellar_gets_its_height_and_terrain_goes() {
        let t = tools();
        json_of(
            &t.paint_terrain(Parameters(PaintTerrain {
                slot: 1,
                points: vec![[3.0, 3.0]],
                radius: None,
                strength: None,
                erase: None,
            }))
            .await,
        );
        json_of(
            &t.add_level(Parameters(AddLevel {
                name: "Cellar".into(),
                below: Some(true),
                switch_to: Some(false),
            }))
            .await,
        );
        let edited = json_of(
            &t.edit_level(Parameters(EditLevel {
                name: "Cellar".into(),
                new_name: None,
                elevation: Some(-12.0),
                height: Some(12.0),
                remove_terrain: None,
                remove_liquids: None,
                remove: None,
            }))
            .await,
        );
        assert_eq!(edited["elevation"], -12.0);
        let map = json_of(&t.get_map().await);
        assert_eq!(map["levels"][0]["name"], "Cellar", "bottom first");
        assert_eq!(map["levels"][0]["elevation"], -12.0);
        assert_eq!(map["levels"][1]["current"], true, "still on the ground");
        assert!(map["current_level"]["terrain_slots"].is_array());
        let removed = json_of(
            &t.edit_level(Parameters(EditLevel {
                name: "Ground floor".into(),
                new_name: None,
                elevation: None,
                height: None,
                remove_terrain: Some(true),
                remove_liquids: None,
                remove: None,
            }))
            .await,
        );
        assert_eq!(removed["terrain_removed"], true);
        let map = json_of(&t.get_map().await);
        assert!(map["current_level"]["terrain_slots"].is_null());
    }

    #[tokio::test]
    async fn an_object_breaks_into_pieces_and_undo_mends_it() {
        let t = tools();
        let placed = json_of(
            &t.place_object(Parameters(PlaceObject {
                asset: hash().as_str().into(),
                x: 3.0,
                y: 3.0,
                rotation: None,
                scale: Some(2.0),
                color: None,
                layer: None,
                on_wall: None,
            }))
            .await,
        );
        let id = placed["id"].as_str().unwrap().to_string();
        let broken = json_of(
            &t.break_object(Parameters(BreakObject {
                id: id.clone(),
                impacts: None,
                line: Some(vec![[2.0, 2.2], [4.0, 3.8]]),
                pieces: Some(4),
                roughness: None,
                seed: None,
            }))
            .await,
        );
        let pieces = broken["pieces"].as_array().unwrap().len();
        assert!(pieces >= 2, "{broken}");
        let list = || async {
            json_of(
                &t.list_objects(Parameters(ListObjects {
                    offset: None,
                    limit: None,
                }))
                .await,
            )
        };
        let objects = list().await;
        assert_eq!(objects["total"], pieces);
        assert_eq!(objects["objects"][0]["piece"], true);
        let missed = t
            .break_object(Parameters(BreakObject {
                id: objects["objects"][0]["id"].as_str().unwrap().into(),
                impacts: Some(vec![[30.0, 30.0]]),
                line: None,
                pieces: None,
                roughness: None,
                seed: None,
            }))
            .await;
        assert_eq!(missed.is_error, Some(true), "an impact off the piece");
        json_of(&t.undo(Parameters(Steps { steps: None })).await);
        let mended = list().await;
        assert_eq!(mended["total"], 1);
        assert_eq!(mended["objects"][0]["id"], id.as_str());
    }

    #[tokio::test]
    async fn objects_move_to_another_level() {
        let t = tools();
        json_of(
            &t.add_level(Parameters(AddLevel {
                name: "Upstairs".into(),
                below: None,
                switch_to: Some(false),
            }))
            .await,
        );
        let placed = json_of(
            &t.place_object(Parameters(PlaceObject {
                asset: hash().as_str().into(),
                x: 1.0,
                y: 1.0,
                rotation: None,
                scale: None,
                color: None,
                layer: None,
                on_wall: None,
            }))
            .await,
        );
        let moved = json_of(
            &t.move_to_level(Parameters(MoveToLevel {
                level: "upstairs".into(),
                objects: Some(vec![placed["id"].as_str().unwrap().into()]),
                fills: None,
                paths: None,
                walls: None,
                lights: None,
            }))
            .await,
        );
        assert_eq!(moved["moved"], 1);
        let list = || async {
            json_of(
                &t.list_objects(Parameters(ListObjects {
                    offset: None,
                    limit: None,
                }))
                .await,
            )
        };
        assert_eq!(list().await["objects"], json!([]), "gone from the ground");
        json_of(
            &t.switch_level(Parameters(SwitchLevel {
                name: "Upstairs".into(),
            }))
            .await,
        );
        assert_eq!(list().await["objects"][0]["id"], placed["id"]);
    }

    #[tokio::test]
    async fn ground_is_filled_pathed_painted_and_flooded() {
        let t = tools();
        let texture = hash().as_str().to_string();
        let fill = json_of(
            &t.add_fill(Parameters(AddFill {
                texture: texture.clone(),
                polygon: None,
                rect: Some([1.0, 1.0, 4.0, 3.0]),
                scale: None,
                color: None,
                layer: None,
            }))
            .await,
        );
        let fills = listed(&t, "fills").await;
        assert_eq!(fills[0]["id"], fill["id"]);
        assert_eq!(fills[0]["polygon"].as_array().unwrap().len(), 4);
        json_of(
            &t.draw_path(Parameters(DrawPath {
                texture: texture.clone(),
                points: vec![[0.0, 5.0], [10.0, 5.0]],
                width: None,
            }))
            .await,
        );
        assert_eq!(listed(&t, "paths").await[0]["width"], 1.5);
        json_of(
            &t.set_terrain_slot(Parameters(SetTerrainSlot {
                slot: 2,
                texture: Some(texture),
                color: None,
                remove: None,
            }))
            .await,
        );
        json_of(
            &t.paint_terrain(Parameters(PaintTerrain {
                slot: 2,
                points: vec![[3.0, 3.0], [8.0, 3.0]],
                radius: None,
                strength: Some(1.0),
                erase: None,
            }))
            .await,
        );
        json_of(
            &t.paint_liquid(Parameters(PaintLiquid {
                kind: Some("lava".into()),
                points: vec![[10.0, 10.0], [14.0, 10.0]],
                radius: Some(2.0),
                erase: None,
            }))
            .await,
        );
        let map = json_of(&t.get_map().await);
        assert!(map["current_level"]["terrain_slots"][1].is_string());
        assert_eq!(map["current_level"]["liquid_areas"], 1);
        // Erasing without a kind takes the lava; remove_liquids clears it.
        json_of(
            &t.paint_liquid(Parameters(PaintLiquid {
                kind: None,
                points: vec![[9.0, 10.0], [15.0, 10.0]],
                radius: Some(3.0),
                erase: Some(true),
            }))
            .await,
        );
        let map = json_of(&t.get_map().await);
        assert_eq!(map["current_level"]["liquid_areas"], 0, "erased");
        json_of(&t.undo(Parameters(Steps { steps: None })).await);
        let removed = json_of(
            &t.edit_level(Parameters(EditLevel {
                name: "Ground floor".into(),
                new_name: None,
                elevation: None,
                height: None,
                remove_terrain: None,
                remove_liquids: Some(true),
                remove: None,
            }))
            .await,
        );
        assert_eq!(removed["liquids_removed"], true);
        json_of(&t.undo(Parameters(Steps { steps: None })).await);
        let map = json_of(&t.get_map().await);
        assert_eq!(map["current_level"]["liquid_areas"], 1, "both undone");
        // Each stroke is one undo step.
        let undone = json_of(&t.undo(Parameters(Steps { steps: Some(2) })).await);
        assert_eq!(undone["undone"][0], "paint liquid");
        assert_eq!(undone["undone"][1], "paint terrain");
        let bad = t
            .set_terrain_slot(Parameters(SetTerrainSlot {
                slot: 5,
                texture: Some(hash().as_str().into()),
                color: None,
                remove: None,
            }))
            .await;
        assert_eq!(bad.is_error, Some(true), "no gaps between slots");
        // A fifth and sixth slot, then one removed.
        for slot in 3..=6 {
            json_of(
                &t.set_terrain_slot(Parameters(SetTerrainSlot {
                    slot,
                    texture: Some(hash().as_str().into()),
                    color: None,
                    remove: None,
                }))
                .await,
            );
        }
        let map = json_of(&t.get_map().await);
        assert_eq!(
            map["current_level"]["terrain_slots"]
                .as_array()
                .unwrap()
                .len(),
            6
        );
        let removed = json_of(
            &t.set_terrain_slot(Parameters(SetTerrainSlot {
                slot: 6,
                texture: None,
                color: None,
                remove: Some(true),
            }))
            .await,
        );
        assert_eq!(removed["slots"], 5);
        // A plain colour slot.
        json_of(
            &t.set_terrain_slot(Parameters(SetTerrainSlot {
                slot: 6,
                texture: None,
                color: Some("#c8b48c".into()),
                remove: None,
            }))
            .await,
        );
        let map = json_of(&t.get_map().await);
        assert_eq!(map["current_level"]["terrain_colors"][5], "#c8b48c");
        let fill_id = fill["id"].as_str().unwrap().to_string();
        json_of(
            &t.delete_elements(Parameters(DeleteElements {
                kind: "fills".into(),
                ids: vec![fill_id],
            }))
            .await,
        );
        assert_eq!(listed(&t, "fills").await, json!([]));
    }

    #[tokio::test]
    async fn notes_lights_and_doors_are_edited() {
        let t = tools();
        let note = json_of(
            &t.add_note(Parameters(AddNote {
                x: 2.0,
                y: 3.0,
                key: None,
                title: Some("Crypt".into()),
                read_aloud: None,
                gm_notes: Some("A ghoul waits.".into()),
            }))
            .await,
        );
        json_of(
            &t.edit_note(Parameters(EditNote {
                id: note["id"].as_str().unwrap().into(),
                key: Some("A1".into()),
                title: None,
                read_aloud: None,
                gm_notes: None,
                position: Some([5.0, 5.0]),
            }))
            .await,
        );
        let notes = listed(&t, "notes").await;
        assert_eq!(notes[0]["key"], "A1");
        assert_eq!(notes[0]["title"], "Crypt");
        assert_eq!(notes[0]["x"], 5.0);
        json_of(
            &t.draw_wall(Parameters(DrawWall {
                points: vec![[0.0, 2.0], [6.0, 2.0]],
                closed: None,
                blocks: None,
                texture: None,
                thickness: None,
            }))
            .await,
        );
        let door = json_of(
            &t.add_door(Parameters(AddDoor {
                x: 3.0,
                y: 2.0,
                kind: None,
                width: None,
            }))
            .await,
        );
        json_of(
            &t.edit_door(Parameters(EditDoor {
                id: door["id"].as_str().unwrap().into(),
                kind: Some("secret".into()),
                open: Some(true),
                width: Some(2.0),
            }))
            .await,
        );
        let doors = listed(&t, "doors").await;
        assert_eq!(doors[0]["kind"], "secret");
        let ends = &doors[0]["ends"];
        let width = ends[1][0].as_f64().unwrap() - ends[0][0].as_f64().unwrap();
        assert_eq!(width.abs(), 2.0);
        assert_eq!(doors[0]["state"], "open");
        let light = json_of(
            &t.add_light(Parameters(AddLight {
                x: 3.0,
                y: 4.0,
                bright: None,
                dim: None,
                color: None,
            }))
            .await,
        );
        json_of(
            &t.edit_light(Parameters(EditLight {
                id: light["id"].as_str().unwrap().into(),
                position: None,
                bright: Some(9.0),
                dim: Some(6.0),
                color: Some("#ff8800".into()),
                on: Some(false),
            }))
            .await,
        );
        let lights = listed(&t, "lights").await;
        assert_eq!(lights[0]["dim"], 6.0);
        assert_eq!(lights[0]["bright"], 6.0, "bright never exceeds dim");
        assert_eq!(lights[0]["color"], "#ff8800");
        assert_eq!(lights[0]["on"], false);
    }

    #[tokio::test]
    async fn objects_are_selected() {
        let t = tools();
        let placed = json_of(
            &t.place_object(Parameters(PlaceObject {
                asset: hash().as_str().into(),
                x: 1.0,
                y: 1.0,
                rotation: None,
                scale: None,
                color: None,
                layer: None,
                on_wall: None,
            }))
            .await,
        );
        let id = placed["id"].as_str().unwrap().to_string();
        json_of(
            &t.select_objects(Parameters(SelectObjects {
                ids: vec![id.clone()],
            }))
            .await,
        );
        let map = json_of(&t.get_map().await);
        assert_eq!(map["selected_objects"], json!([id]));
    }

    #[tokio::test]
    async fn the_map_is_resized_and_its_grid_changed() {
        let t = tools();
        let map = json_of(
            &t.set_map(Parameters(SetMap {
                width: Some(20.0),
                height: None,
                grid: Some("hex_row".into()),
                cell_size: None,
                darkness: Some(0.7),
            }))
            .await,
        );
        assert_eq!(map["size_cells"][0], 20.0);
        assert_eq!(map["grid"]["kind"], "HexRow");
        let undone = json_of(&t.undo(Parameters(Steps { steps: None })).await);
        assert_eq!(undone["undone"][0], "change map", "one step");
        let map = json_of(&t.get_map().await);
        assert_eq!(map["grid"]["kind"], "Square");
        let bad = t
            .set_map(Parameters(SetMap {
                width: Some(0.0),
                height: None,
                grid: None,
                cell_size: None,
                darkness: None,
            }))
            .await;
        assert_eq!(bad.is_error, Some(true));
    }

    #[tokio::test]
    async fn scattering_places_copies_on_a_named_layer() {
        let t = tools();
        let scattered = json_of(
            &t.scatter_objects(Parameters(ScatterObjects {
                assets: vec![hash().as_str().into()],
                colors: None,
                points: vec![[10.0, 10.0], [20.0, 10.0]],
                radius: Some(3.0),
                density: Some(0.5),
                scale_jitter: None,
                seed: Some(7),
                layer: Some("overhead".into()),
            }))
            .await,
        );
        let placed = scattered["placed"].as_u64().unwrap();
        assert!(placed > 5, "{placed}");
        let listed = json_of(
            &t.list_objects(Parameters(ListObjects {
                offset: None,
                limit: None,
            }))
            .await,
        );
        assert_eq!(listed["objects"][0]["layer"], "Overhead");
        let unknown = t
            .scatter_objects(Parameters(ScatterObjects {
                assets: vec![hash().as_str().into()],
                colors: None,
                points: vec![[1.0, 1.0]],
                radius: None,
                density: None,
                scale_jitter: None,
                seed: None,
                layer: Some("Cellar".into()),
            }))
            .await;
        assert_eq!(unknown.is_error, Some(true), "no such layer");
    }

    #[tokio::test]
    async fn levels_are_renamed_and_removed_and_layers_hidden() {
        let t = tools();
        json_of(
            &t.add_level(Parameters(AddLevel {
                name: "Attic".into(),
                below: None,
                switch_to: None,
            }))
            .await,
        );
        json_of(
            &t.edit_level(Parameters(EditLevel {
                name: "attic".into(),
                new_name: Some("Loft".into()),
                elevation: None,
                height: None,
                remove_terrain: None,
                remove_liquids: None,
                remove: None,
            }))
            .await,
        );
        let map = json_of(&t.get_map().await);
        assert_eq!(map["levels"][1]["name"], "Loft");
        json_of(
            &t.edit_level(Parameters(EditLevel {
                name: "Loft".into(),
                new_name: None,
                elevation: None,
                height: None,
                remove_terrain: None,
                remove_liquids: None,
                remove: Some(true),
            }))
            .await,
        );
        let map = json_of(&t.get_map().await);
        assert_eq!(map["levels"].as_array().unwrap().len(), 1);
        json_of(
            &t.set_layer(Parameters(SetLayer {
                name: "Overhead".into(),
                visible: false,
            }))
            .await,
        );
        let map = json_of(&t.get_map().await);
        let overhead = map["layers"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["name"] == "Overhead")
            .unwrap();
        assert_eq!(overhead["visible"], false);
    }

    #[tokio::test]
    async fn assets_are_previewed_as_named_thumbnails() {
        let t = tools();
        let shown = t
            .preview_assets(Parameters(PreviewAssets {
                assets: vec![hash().as_str().into()],
                size: Some(32),
            }))
            .await;
        assert_ne!(shown.is_error, Some(true), "{shown:?}");
        let label = &shown.content[0].as_text().unwrap().text;
        assert!(label.starts_with("Barrel"), "{label}");
        assert!(shown.content[1].as_image().is_some());
        let none = t
            .preview_assets(Parameters(PreviewAssets {
                assets: vec![],
                size: None,
            }))
            .await;
        assert_eq!(none.is_error, Some(true));
    }

    #[tokio::test]
    async fn the_library_is_summarized() {
        let t = tools();
        let overview = json_of(
            &t.asset_overview(Parameters(AssetOverview {
                query: None,
                category: None,
                tag_set: None,
            }))
            .await,
        );
        assert_eq!(overview["assets"], 1);
        assert_eq!(overview["categories"]["objects"], 1);
        assert_eq!(overview["tag_sets"]["Furniture"], 1);
        let set = json_of(
            &t.asset_overview(Parameters(AssetOverview {
                query: None,
                category: None,
                tag_set: Some("furniture".into()),
            }))
            .await,
        );
        assert_eq!(set["tags"]["Barrels"], 1);
        let first = set["tags"].as_object().unwrap().keys().next().unwrap();
        assert_eq!(first, "Barrels", "busiest first");
    }

    #[tokio::test]
    async fn wall_mounted_assets_hang_on_walls() {
        let t = tools();
        json_of(
            &t.draw_wall(Parameters(DrawWall {
                points: vec![[0.0, 2.0], [6.0, 2.0]],
                closed: None,
                blocks: None,
                texture: None,
                thickness: None,
            }))
            .await,
        );
        let place = |y: f64, on_wall| PlaceObject {
            asset: sconce().as_str().into(),
            x: 3.0,
            y,
            rotation: Some(45.0),
            scale: None,
            color: None,
            layer: None,
            on_wall,
        };
        // Below the wall: flush against it (half its depth away), its top
        // (the side mounted on the wall) towards the wall.
        let hung = json_of(&t.place_object(Parameters(place(2.6, None))).await);
        assert_eq!(hung["hung_on_wall"], true);
        assert_eq!(hung["y"], 2.25);
        assert_eq!(hung["rotation"], 0.0);
        let above = json_of(&t.place_object(Parameters(place(1.5, None))).await);
        assert_eq!(above["y"], 1.75);
        assert_eq!(above["rotation"], 180.0);
        let free = json_of(&t.place_object(Parameters(place(2.6, Some(false)))).await);
        assert_eq!(free["hung_on_wall"], false);
        assert_eq!(free["rotation"], 45.0);
        let far = json_of(&t.place_object(Parameters(place(5.0, None))).await);
        assert_eq!(far["hung_on_wall"], false, "too far from the wall");
    }

    /// A fresh directory for files a test writes.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mapsloth-mcp-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[tokio::test]
    async fn walls_paths_fills_and_portals_are_edited() {
        let t = tools();
        let wall = json_of(
            &t.draw_wall(Parameters(DrawWall {
                points: vec![[0.0, 0.0], [4.0, 0.0]],
                closed: None,
                blocks: None,
                texture: None,
                thickness: None,
            }))
            .await,
        );
        json_of(
            &t.edit_wall(Parameters(EditWall {
                id: wall["id"].as_str().unwrap().into(),
                points: Some(vec![[0.0, 0.0], [6.0, 0.0], [6.0, 3.0]]),
                blocks: Some("terrain".into()),
                texture: None,
                thickness: None,
            }))
            .await,
        );
        let walls = listed(&t, "walls").await;
        assert_eq!(walls[0]["points"].as_array().unwrap().len(), 3);
        assert_eq!(walls[0]["blocks"], "terrain");
        let undone = json_of(&t.undo(Parameters(Steps { steps: None })).await);
        assert_eq!(undone["undone"], json!(["edit wall"]), "one step");
        let texture = hash().as_str().to_string();
        json_of(
            &t.edit_wall(Parameters(EditWall {
                id: wall["id"].as_str().unwrap().into(),
                points: None,
                blocks: None,
                texture: Some(texture.clone()),
                thickness: Some(0.4),
            }))
            .await,
        );
        assert_eq!(listed(&t, "walls").await[0]["thickness"], 0.4);
        json_of(
            &t.edit_wall(Parameters(EditWall {
                id: wall["id"].as_str().unwrap().into(),
                points: None,
                blocks: None,
                texture: None,
                thickness: Some(0.0),
            }))
            .await,
        );
        assert_ne!(
            listed(&t, "walls").await[0]["thickness"],
            0.4,
            "0: back to the texture's thickness"
        );

        let path = json_of(
            &t.draw_path(Parameters(DrawPath {
                texture: texture.clone(),
                points: vec![[0.0, 5.0], [8.0, 5.0]],
                width: None,
            }))
            .await,
        );
        json_of(
            &t.edit_path(Parameters(EditPath {
                id: path["id"].as_str().unwrap().into(),
                points: None,
                width: Some(3.0),
                texture: None,
                smooth: Some(false),
                fade: None,
                closed: None,
            }))
            .await,
        );
        assert_eq!(listed(&t, "paths").await[0]["width"], 3.0);

        let fill = json_of(
            &t.add_fill(Parameters(AddFill {
                texture,
                polygon: None,
                rect: Some([0.0, 0.0, 2.0, 2.0]),
                scale: None,
                color: Some("#ff0000".into()),
                layer: None,
            }))
            .await,
        );
        json_of(
            &t.edit_fill(Parameters(EditFill {
                id: fill["id"].as_str().unwrap().into(),
                polygon: None,
                rect: Some([1.0, 1.0, 5.0, 5.0]),
                texture: None,
                scale: Some(0.5),
                color: Some("none".into()),
            }))
            .await,
        );
        assert_eq!(
            listed(&t, "fills").await[0]["polygon"][2],
            json!([6.0, 6.0])
        );

        let portal = json_of(
            &t.add_portal(Parameters(AddPortal {
                entrance: [1.0, 1.0, 1.0, 1.0],
                target: None,
                target_level: None,
                label: None,
                trigger: None,
            }))
            .await,
        );
        let id = portal["id"].as_str().unwrap().to_string();
        let edit = |target, unlink| EditPortal {
            id: id.clone(),
            label: Some("Well".into()),
            trigger: Some("gm".into()),
            entrance: None,
            target,
            unlink,
            bidirectional: Some(false),
            active: None,
        };
        json_of(
            &t.edit_portal(Parameters(edit(Some([9.0, 9.0, 1.0, 1.0]), None)))
                .await,
        );
        let portals = listed(&t, "portals").await;
        assert_eq!(portals[0]["label"], "Well");
        assert_eq!(portals[0]["trigger"], "gm");
        assert_eq!(portals[0]["target"]["area"], json!([9.0, 9.0, 1.0, 1.0]));
        json_of(&t.edit_portal(Parameters(edit(None, Some(true)))).await);
        assert!(listed(&t, "portals").await[0]["target"].is_null());
    }

    #[tokio::test]
    async fn prefabs_are_saved_listed_and_stamped() {
        let t = tools();
        let placed = json_of(
            &t.place_object(Parameters(PlaceObject {
                asset: hash().as_str().into(),
                x: 3.0,
                y: 3.0,
                rotation: None,
                scale: None,
                color: None,
                layer: None,
                on_wall: None,
            }))
            .await,
        );
        let saved = json_of(
            &t.save_prefab(Parameters(SavePrefab {
                name: "Barrel pile".into(),
                objects: vec![placed["id"].as_str().unwrap().into()],
                lights: None,
            }))
            .await,
        );
        assert_eq!(saved["name"], "Barrel pile");
        let list = json_of(&t.list_prefabs().await);
        assert_eq!(list[0]["name"], "Barrel pile");
        let stamped = json_of(
            &t.stamp_prefab(Parameters(StampPrefab {
                prefab: "barrel pile".into(),
                x: 10.0,
                y: 10.0,
                rotation: None,
                layer: None,
            }))
            .await,
        );
        assert_eq!(stamped["objects"].as_array().unwrap().len(), 1);
        let missing = t
            .stamp_prefab(Parameters(StampPrefab {
                prefab: "Tower".into(),
                x: 0.0,
                y: 0.0,
                rotation: None,
                layer: None,
            }))
            .await;
        assert_eq!(missing.is_error, Some(true));
    }

    #[tokio::test]
    async fn maps_are_saved_opened_created_and_exported_without_losing_work() {
        let t = tools();
        let dir = scratch("files");
        let file = dir.join("tavern.slothmap");
        let save = |path: Option<&Path>, overwrite| SaveMap {
            path: path.map(|p| p.display().to_string()),
            overwrite,
        };
        let no_file = t.save_map(Parameters(save(None, None))).await;
        assert_eq!(no_file.is_error, Some(true), "nowhere to save yet");
        let wrong = t
            .save_map(Parameters(save(Some(&dir.join("x.png")), None)))
            .await;
        assert_eq!(wrong.is_error, Some(true), "only .slothmap");
        json_of(&t.save_map(Parameters(save(Some(&file), None))).await);
        let map = json_of(&t.get_map().await);
        assert_eq!(map["file"]["unsaved_changes"], false);
        assert_eq!(map["file"]["path"], file.display().to_string());

        // Unsaved changes are never dropped unless asked to.
        json_of(
            &t.add_note(Parameters(AddNote {
                x: 1.0,
                y: 1.0,
                key: None,
                title: None,
                read_aloud: None,
                gm_notes: None,
            }))
            .await,
        );
        let new = |discard_changes| NewMap {
            width: 10.0,
            height: 8.0,
            discard_changes,
        };
        let refused = t.new_map(Parameters(new(None))).await;
        assert_eq!(refused.is_error, Some(true));
        json_of(&t.new_map(Parameters(new(Some(true)))).await);
        assert_eq!(
            json_of(&t.get_map().await)["size_cells"],
            json!([10.0, 8.0])
        );

        // Another file is only replaced when asked to.
        let other = dir.join("other.slothmap");
        std::fs::write(&other, b"").unwrap();
        let kept = t.save_map(Parameters(save(Some(&other), None))).await;
        assert_eq!(kept.is_error, Some(true));
        json_of(&t.save_map(Parameters(save(Some(&other), Some(true)))).await);

        json_of(
            &t.open_map(Parameters(OpenMap {
                path: file.display().to_string(),
                discard_changes: None,
            }))
            .await,
        );
        let map = json_of(&t.get_map().await);
        assert_eq!(map["file"]["path"], file.display().to_string());
        assert_eq!(map["size_cells"], json!([40.0, 30.0]));

        let export = |path: PathBuf, overwrite| ExportMap {
            path: path.display().to_string(),
            pixels_per_cell: Some(10),
            overwrite,
        };
        let unknown = t
            .export_map(Parameters(export(dir.join("map.xyz"), None)))
            .await;
        let text = &unknown.content[0].as_text().unwrap().text;
        assert!(text.contains("Text (.txt)"), "{text}");
        let out = dir.join("map.txt");
        let exported = json_of(&t.export_map(Parameters(export(out.clone(), None))).await);
        // Into a folder of its own.
        let written = dir.join("map").join("map.txt");
        assert_eq!(exported["files"], json!([written.display().to_string()]));
        assert_eq!(std::fs::read_to_string(&written).unwrap(), "1");
        let again = t.export_map(Parameters(export(out.clone(), None))).await;
        assert_eq!(again.is_error, Some(true), "exists");
        json_of(&t.export_map(Parameters(export(out, Some(true)))).await);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn layers_are_added_edited_filled_and_removed() {
        let t = tools();
        let names = |m: &Value| -> Vec<String> {
            m["layers"]
                .as_array()
                .unwrap()
                .iter()
                .map(|l| l["name"].as_str().unwrap().to_string())
                .collect()
        };
        let added = json_of(
            &t.add_layer(Parameters(AddLayer {
                name: "Roofs".into(),
                kind: Some("overhead".into()),
                above: Some("Overhead".into()),
            }))
            .await,
        );
        assert_eq!(
            names(&added),
            ["Floor", "Objects", "Overhead", "Roofs", "GM"]
        );
        let fill = json_of(
            &t.add_fill(Parameters(AddFill {
                texture: hash().as_str().into(),
                polygon: None,
                rect: Some([1.0, 1.0, 2.0, 2.0]),
                scale: None,
                color: None,
                layer: Some("roofs".into()),
            }))
            .await,
        );
        let edited = json_of(
            &t.edit_layer(Parameters(EditLayer {
                name: "Roofs".into(),
                new_name: Some("Thatch".into()),
                kind: None,
                visible: None,
                opacity: Some(0.5),
                move_by: Some(-1),
                remove: None,
            }))
            .await,
        );
        assert_eq!(
            names(&edited),
            ["Floor", "Objects", "Thatch", "Overhead", "GM"]
        );
        let placed = json_of(
            &t.place_object(Parameters(PlaceObject {
                asset: hash().as_str().into(),
                x: 1.0,
                y: 1.0,
                rotation: None,
                scale: None,
                color: None,
                layer: None,
                on_wall: None,
            }))
            .await,
        );
        let moved = json_of(
            &t.move_to_layer(Parameters(MoveToLayer {
                layer: "Thatch".into(),
                objects: Some(vec![placed["id"].as_str().unwrap().into()]),
                fills: None,
            }))
            .await,
        );
        assert_eq!(moved["moved"], 1);
        let removed = json_of(
            &t.edit_layer(Parameters(EditLayer {
                name: "Thatch".into(),
                new_name: None,
                kind: None,
                visible: None,
                opacity: None,
                move_by: None,
                remove: Some(true),
            }))
            .await,
        );
        assert_eq!(names(&removed), ["Floor", "Objects", "Overhead", "GM"]);
        // Its content moved down onto Objects.
        let fills = listed(&t, "fills").await;
        assert_eq!(fills[0]["id"], fill["id"]);
        let objects = json_of(
            &t.list_objects(Parameters(ListObjects {
                offset: None,
                limit: None,
            }))
            .await,
        );
        assert_eq!(objects["objects"][0]["layer"], "Objects");
    }

    #[tokio::test]
    async fn a_screenshot_is_a_png() {
        let t = tools();
        let shot = t
            .screenshot(Parameters(Screenshot {
                pixels_per_cell: Some(8),
                area: Some([0.0, 0.0, 4.0, 3.0]),
                overlay: None,
                lighting: None,
            }))
            .await;
        assert_ne!(shot.is_error, Some(true), "{shot:?}");
        let text = &shot.content[1].as_text().unwrap().text;
        assert!(text.starts_with("32×24 px"), "{text}");
    }
}
