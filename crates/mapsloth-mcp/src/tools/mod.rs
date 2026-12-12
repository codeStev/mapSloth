//! The MCP tools. Each runs its work on the app's main thread through the
//! [`Host`] and answers with JSON text (or an image). Coordinates are grid
//! cells (x right, y down, (0, 0) the map's top-left corner); ids are the
//! 32-digit hex strings the tools return.

mod assets;
mod elements;
mod files;
mod ground;
mod layout;
mod map;
mod objects;

use mapsloth_application::{
    arrange::{self, Arrange},
    bake::{BakeOptions, bake, for_export},
    breaking,
    document::place_object,
    doors, fills,
    fluids::{self, FluidField, LiquidBrush, LiquidEraser},
    layers, levels, lights,
    limits::{self, OutOfRange},
    notes, paths, portals,
    ports::{AssetQuery, DecodedImage, FacetCount},
    prefabs,
    scatter::{Rng, Scatter, scatter, unscatter},
    selection::{self, Element, Selection},
    snap::SnapMode,
    terrain::{self, Brush},
    tiles, wall_check,
    walls::{self, WallLook, WallSnap, hang_on_wall},
};
use mapsloth_domain::{
    color::{Appearance, Color},
    command::{
        Command, CommandError, MAX_MAP_CELLS, RenameMapCommand, ResizeMapCommand,
        SetDarknessCommand, SetGridCommand, SetLayerCommand,
    },
    door::{DoorKind, DoorSound, DoorState},
    fill::rectangle,
    fluid::FluidKind,
    geometry::{Point, Rect, Transform},
    id::{
        AnchorId, DoorId, FillId, LayerId, LevelId, LightId, NoteId, ObjectId, PathId, PortalId,
        WallId,
    },
    light::{LightAnimation, LightAnimationKind},
    note::Note,
    portal::{Anchor, Target, Trigger},
    scene::{ContentHash, GridKind, LayerKind, Scene},
    terrain::{MAX_SLOTS, Surface},
    wall::{Blocking, OneWay, Proximity, ProximityMode},
};
use std::{
    cmp::Reverse,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};

use mapsloth_plugin_api::{
    Connection, Destination, DocumentState, Documents, Host, HostContext, HostGone, LinkError,
    SceneOptions, SceneState, VttFolder, VttLink, VttTarget, World, existing_export_files,
    export_path,
};
use rmcp::{
    ErrorData as McpError, RoleServer, ServerHandler,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{
        CallToolResult, ContentBlock as Content, GetPromptRequestParams, GetPromptResponse,
        Implementation, ListPromptsResult, PaginatedRequestParams, ServerCapabilities,
        ServerConfig,
    },
    schemars,
    service::RequestContext,
    tool, tool_handler, tool_router,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tokio::task;

use crate::{Ports, guidance, lighting, overlay, params::*, png, snapshot::AssetFacts};

/// How far (cells) from a wall a wall-mounted asset still hangs on it.
const WALL_REACH: f64 = 1.0;

/// Longest side of a screenshot in pixels.
const MAX_SIDE: f64 = 2048.0;
/// Longest side of the bake a screenshot is cut from (the map, or for a
/// close-up the whole cells around it).
const MAX_BAKE_SIDE: f64 = 4096.0;

/// The MCP server's tools, one instance per client session.
#[derive(Clone)]
pub struct MapSlothMcp {
    host: Host,
    /// Images, prefabs and exporters, used on the server's threads.
    ports: Arc<Ports>,
}

/// Refuses a tool call whose value is beyond the editor's limits
/// (`limits`): returns the tool's error at once.
macro_rules! check {
    ($e:expr) => {
        if let Err(e) = $e {
            return fail(e.to_string());
        }
    };
}
use check;

/// Points as MCP sends them, if within the limits.
fn checked_points(points: &[[f64; 2]]) -> Result<(), OutOfRange> {
    limits::points(points_of(points)).map(|_| ())
}

/// `[x, y]` within the limits.
fn checked_xy(x: f64, y: f64) -> Result<(), OutOfRange> {
    limits::point(Point::new(x, y)).map(|_| ())
}

/// `[x, y, width, height]` within the limits.
fn checked_rect([x, y, w, h]: [f64; 4]) -> Result<(), OutOfRange> {
    checked_xy(x, y)?;
    checked_xy(x + w, y + h)
}

/// `value` (if given) checked by `check`.
fn checked<T: Copy, R>(
    value: Option<T>,
    check: impl FnOnce(T) -> Result<R, OutOfRange>,
) -> Result<(), OutOfRange> {
    value.map(check).transpose().map(|_| ())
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

/// `animation` changed by an MCP call's `kind` ("none": steady), `speed`
/// and `intensity` (ADR-0082).
fn light_animation(
    animation: Option<LightAnimation>,
    kind: Option<&str>,
    speed: Option<f64>,
    intensity: Option<f64>,
) -> Result<Option<LightAnimation>, String> {
    let mut animation = match kind {
        Some("none") => return Ok(None),
        Some(key) => {
            let kind = LightAnimationKind::from_key(key).ok_or_else(|| {
                let names: Vec<&str> = LightAnimationKind::ALL.iter().map(|k| k.key()).collect();
                format!(
                    "unknown light animation {key}; use none or one of {}",
                    names.join(", ")
                )
            })?;
            Some(animation.map_or_else(
                || LightAnimation::new(kind),
                |a| LightAnimation { kind, ..a },
            ))
        }
        None => animation,
    };
    if let Some(a) = animation.as_mut() {
        let level = |v: f64| v.round().clamp(0.0, 10.0) as u8;
        if let Some(s) = speed {
            a.speed = level(s);
        }
        if let Some(i) = intensity {
            a.intensity = level(i);
        }
        *a = a.clamped();
    }
    Ok(animation)
}

/// A door sound by its name (ADR-0081); "" or "default": the VTT's.
fn door_sound(name: &str) -> Result<Option<DoorSound>, String> {
    if name.is_empty() || name == "default" {
        return Ok(None);
    }
    DoorSound::from_key(name).map(Some).ok_or_else(|| {
        let names: Vec<&str> = DoorSound::ALL.iter().map(|s| s.key()).collect();
        format!("unknown door sound {name}; use one of {}", names.join(", "))
    })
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

/// Most dabs one stroke may have (about 20 map sides at the smallest
/// brush).
const MAX_DABS: usize = 200_000;

/// Dabs along `points`, at most `spacing` apart, starting at the first;
/// an error if that would be more than [`MAX_DABS`].
fn stroke(points: &[Point], spacing: f64) -> Result<Vec<Point>, String> {
    let too_long = || format!("the stroke is too long (at most {MAX_DABS} dabs); split it");
    let mut steps = Vec::with_capacity(points.len());
    let mut total = 1.0;
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let n = ((b.x - a.x).hypot(b.y - a.y) / spacing).ceil().max(1.0);
        total += n;
        // `max` turned NaN into 1; an infinite length is caught here.
        if total > MAX_DABS as f64 {
            return Err(too_long());
        }
        steps.push(n as usize);
    }
    let mut out: Vec<Point> = points.first().copied().into_iter().collect();
    for (pair, steps) in points.windows(2).zip(steps) {
        let (a, b) = (pair[0], pair[1]);
        out.extend((1..=steps).map(|i| {
            let t = i as f64 / steps as f64;
            Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
        }));
    }
    Ok(out)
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
            // Its objects go to Foundry as tiles (hidden on GM layers),
            // not into the image (ADR-0084).
            "tiles": tiles::sends_tiles(l),
            "hidden_tiles": tiles::hidden(l),
            // Paint sheets on the layer (ADR-0056), bottom first: what
            // they lie on and their slots, like the terrain's.
            "paints": terrain::sheets_all(scene, l.id).iter().map(|(_, p)| json!({
                "above": p.above.map(|a| id_text(a.0)),
                "slots": p.terrain.slots.iter().map(|s| s.as_ref().map(ContentHash::as_str)).collect::<Vec<_>>(),
                "colors": p.terrain.colors.iter().map(|c| c.map(Color::to_hex)).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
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
#[serde(deny_unknown_fields)]
pub struct ListObjects {
    /// Skip this many objects (paging); default 0.
    pub offset: Option<usize>,
    /// At most this many objects; default 200.
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListElements {
    /// What to list (current level): "walls", "doors", "lights", "notes",
    /// "fills", "paths" or "portals".
    pub kind: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchAssets {
    /// Search words (name, tag, folder); empty = everything.
    pub query: String,
    /// Only this category (e.g. "objects", "terrain", "walls", "portals").
    pub category: Option<String>,
    /// Only this pack (its id, as asset_overview lists it).
    pub pack: Option<String>,
    /// Only assets with at least one of these tags or tag sets (by name, e.g.
    /// "[FA] Clutter" for all of its tags; asset_overview lists both).
    pub tags: Option<Vec<String>>,
    /// Skip this many results (paging); default 0.
    pub offset: Option<usize>,
    /// At most this many results; default 20, at most 100.
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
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
#[serde(deny_unknown_fields)]
pub struct PlaceObjects {
    /// The objects to place, bottom to top; each like place_object's arguments.
    pub objects: Vec<PlaceObject>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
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
#[serde(deny_unknown_fields)]
pub struct RecolorObjects {
    /// The objects' ids.
    pub ids: Vec<String>,
    /// "#rrggbb", or empty for the assets' own colours.
    pub color: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ObjectIds {
    /// The objects' ids.
    pub ids: Vec<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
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
#[serde(deny_unknown_fields)]
pub struct AddDoor {
    /// A point on a wall (cells); the door is centred there.
    pub x: f64,
    pub y: f64,
    /// "door" (default), "window", "secret", "portcullis" or "gate".
    pub kind: Option<String>,
    /// Width in cells; default 1.
    pub width: Option<f64>,
    /// The sound it makes in VTTs that play one, e.g. "woodBasic",
    /// "woodCreaky", "stoneBasic", "metal", "jail", "magicDoor" (Foundry's
    /// names); default: the VTT's.
    pub sound: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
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
    /// Beam width in degrees, 1 to 360; default 360 (all around).
    pub angle: Option<f64>,
    /// Where the beam points, degrees clockwise from straight down
    /// (90 = left, 180 = up, 270 = right); default 0.
    pub rotation: Option<f64>,
    /// How it moves in VTTs that animate lights (Foundry's names), e.g.
    /// "flame" (a torch), "torch" (flickering), "pulse", "fog", "fairy",
    /// "ghost", "starlight"; "none": steady.
    pub animation: Option<String>,
    /// Animation speed 0–10 (default 5).
    pub animation_speed: Option<f64>,
    /// Animation intensity 1–10 (default 5).
    pub animation_intensity: Option<f64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Steps {
    /// How many steps; default 1.
    pub steps: Option<usize>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Screenshot {
    /// Pixels per cell; default 32 (lowered so the longest side stays ≤ 2048,
    /// and the map's longest side ≤ 4096).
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

impl MapSlothMcp {
    /// All tools, one router per area.
    pub(crate) fn tool_router() -> ToolRouter<Self> {
        Self::map_router()
            + Self::objects_router()
            + Self::elements_router()
            + Self::ground_router()
            + Self::layout_router()
            + Self::assets_router()
            + Self::files_router()
    }
}

/// `scene` cut down to the whole cells around `area` (cells: x, y, width,
/// height, within the map), so a close-up bakes only them: content moved
/// so they start at the map's corner (an even number of rows or columns on
/// hex grids, which stagger). Returns the scene and where `area` is in it.
fn framed(mut scene: Scene, area: [f64; 4]) -> (Scene, [f64; 4]) {
    let size = scene.size;
    let x0 = area[0].clamp(0.0, size.x).floor();
    let y0 = area[1].clamp(0.0, size.y).floor();
    let (x0, y0) = match scene.grid.kind {
        GridKind::HexColumn => (x0 - x0.rem_euclid(2.0), y0),
        GridKind::HexRow => (x0, y0 - y0.rem_euclid(2.0)),
        GridKind::Square | GridKind::None => (x0, y0),
    };
    let x1 = (area[0] + area[2]).clamp(0.0, size.x).ceil().max(x0 + 1.0);
    let y1 = (area[1] + area[3]).clamp(0.0, size.y).ceil().max(y0 + 1.0);
    let cut = ResizeMapCommand::shifted(Point::new(x1 - x0, y1 - y0), Point::new(-x0, -y0));
    match cut.apply(&mut scene) {
        Ok(_) => (scene, [area[0] - x0, area[1] - y0, area[2], area[3]]),
        // Not expected (whole, even shifts); the whole map then.
        Err(_) => (scene, area),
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

    async fn list_prompts(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListPromptsResult, McpError> {
        Ok(ListPromptsResult::with_all_items(guidance::prompts()))
    }

    async fn get_prompt(
        &self,
        request: GetPromptRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<GetPromptResponse, McpError> {
        guidance::prompt(&request.name).map(GetPromptResponse::Complete)
    }
}

/// Who the server is and how to use it (shared with the stdio bridge).
pub fn server_info() -> ServerConfig {
    ServerConfig::new(
        ServerCapabilities::builder()
            .enable_tools()
            .enable_prompts()
            .build(),
    )
    .with_server_info(Implementation::new("mapsloth", env!("CARGO_PKG_VERSION")))
    .with_instructions(guidance::INSTRUCTIONS)
}

#[cfg(test)]
pub(crate) mod tests;
