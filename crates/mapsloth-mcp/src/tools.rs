//! The MCP tools. Each runs its work on the app's main thread through the
//! [`Host`] and answers with JSON text (or an image). Coordinates are grid
//! cells (x right, y down, (0, 0) the map's top-left corner); ids are the
//! 32-digit hex strings the tools return.

use mapsloth_application::{
    bake::{BakeOptions, bake},
    document::place_object,
    doors, lights,
    ports::{AssetQuery, DecodedImage},
    selection::{self, Selection},
    snap::SnapMode,
    walls::{self, WallSnap},
};
use mapsloth_domain::{
    color::{Appearance, Color},
    door::DoorKind,
    geometry::{Point, Transform},
    id::ObjectId,
    scene::{ContentHash, Scene},
    wall::Blocking,
};
use mapsloth_plugin_api::{Host, HostContext, HostGone};
use rmcp::{
    ServerHandler,
    handler::server::wrapper::Parameters,
    model::{
        CallToolResult, ContentBlock as Content, Implementation, ServerCapabilities, ServerConfig,
    },
    schemars, tool, tool_handler, tool_router,
};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::task;

use crate::png;

/// Longest side of a screenshot in pixels.
const MAX_SIDE: f64 = 2048.0;

/// The MCP server's tools, one instance per client session.
#[derive(Clone)]
pub struct MapSlothMcp {
    host: Host,
}

fn ok(value: Value) -> CallToolResult {
    let text = serde_json::to_string_pretty(&value).unwrap_or_else(|e| e.to_string());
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
        })).collect::<Vec<_>>(),
        "layers": scene.layers.iter().map(|l| json!({
            "name": l.name,
            "kind": format!("{:?}", l.kind),
            "visible": l.visible,
        })).collect::<Vec<_>>(),
        "current_level": {
            "objects": scene.objects.len(),
            "walls": scene.level_walls().count(),
            "doors": scene.level_doors().count(),
            "lights": scene.level_lights().count(),
            "notes": scene.level_notes().count(),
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
    /// What to list: "walls", "doors", "lights" or "notes" (current level).
    pub kind: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SearchAssets {
    /// Search words (name, tag, folder); empty = everything.
    pub query: String,
    /// Only this category (e.g. "objects", "terrain", "walls", "portals").
    pub category: Option<String>,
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
}

impl MapSlothMcp {
    /// Tools working on `host`'s map.
    pub fn new(host: Host) -> Self {
        Self { host }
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

#[tool_router]
impl MapSlothMcp {
    #[tool(
        description = "The open map: name, size in cells, grid, levels, layers, how many objects/walls/doors/lights/notes the current level has, the selection, and what undo/redo would do."
    )]
    async fn get_map(&self) -> CallToolResult {
        self.on_main(|cx| ok(map_info(cx))).await
    }

    #[tool(
        description = "Objects on the current level, bottom to top: id, asset hash and name, centre (cells), rotation, scale and layer."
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
                other => {
                    return fail(format!(
                        "unknown kind {other}: use walls, doors, lights or notes"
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
                limit: p.limit.unwrap_or(20).min(100),
                ..AssetQuery::default()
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
            let Some(layer) = cx.target_layer else {
                return fail("the map has no layer for objects");
            };
            let color = match p.color.as_deref() {
                Some(_) => match parse_color(p.color.as_deref()) {
                    Ok(c) => c,
                    Err(e) => return fail(e),
                },
                None => cx.color,
            };
            let scale = p.scale.unwrap_or(1.0);
            let transform = Transform {
                position: Point::new(p.x, p.y),
                rotation: p.rotation.unwrap_or(0.0).rem_euclid(360.0),
                scale: Point::new(scale, scale),
                ..Transform::at(Point::new(p.x, p.y))
            };
            let appearance = Appearance {
                mask_color: color.filter(|_| cx.assets.colorable(&asset)),
                tint: color.filter(|_| cx.assets.tintable(&asset)),
            };
            match place_object(cx.editor, cx.ids, layer, asset, transform, appearance) {
                Ok(id) => ok(json!({ "id": id_text(id.0) })),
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
        description = "Draw a wall through points (cells); points on existing walls join them. closed=true makes a room. One undo step."
    )]
    async fn draw_wall(&self, Parameters(p): Parameters<DrawWall>) -> CallToolResult {
        self.on_main(move |cx| {
            if p.points.len() < 2 {
                return fail("a wall needs at least two points");
            }
            let blocks = match p.blocks.as_deref().unwrap_or("wall") {
                "wall" => Blocking::WALL,
                "terrain" => Blocking::TERRAIN,
                "invisible" => Blocking::INVISIBLE,
                "ethereal" => Blocking::ETHEREAL,
                other => return fail(format!("unknown wall kind {other}")),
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
            match walls::add_wall(cx.editor, cx.ids, &snaps, blocks) {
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
        self.on_main(move |cx| {
            let scene = cx.editor.scene();
            let area = p.area.unwrap_or([0.0, 0.0, scene.size.x, scene.size.y]);
            let longest = area[2].max(area[3]).max(0.1);
            let ppc = f64::from(p.pixels_per_cell.unwrap_or(32))
                .min(MAX_SIDE / longest)
                .max(1.0) as u32;
            let baked = match bake(
                scene,
                cx.assets,
                cx.images,
                BakeOptions {
                    pixels_per_cell: ppc,
                },
            ) {
                Ok(b) => b,
                Err(e) => return fail(e.to_string()),
            };
            let image = crop(&baked.image, area, ppc);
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
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("mapsloth", env!("CARGO_PKG_VERSION")))
            .with_instructions(
            "MapSloth battlemap editor. Coordinates are grid cells (x right, y down, origin top-left). \
             Start with get_map; find assets with search_assets and place them by hash. Every edit \
             is one undo step in the app and shows live; the user may edit at the same time, so \
             read the map again before relying on earlier answers. Use screenshot to look at the result.",
        )
    }
}

#[cfg(test)]
mod tests {
    use std::{path::Path, sync::mpsc, thread};

    use mapsloth_application::{
        document::{Document, new_scene},
        ports::{
            AssetError, AssetFacets, AssetImages, AssetLibrary, AssetSummary, ImportReport,
            NoAssets, PackInfo, SequentialIdGenerator,
        },
    };
    use mapsloth_plugin_api::HostJob;

    use super::*;

    fn hash() -> ContentHash {
        ContentHash::parse(&format!("sha256-{}", "a".repeat(64))).unwrap()
    }

    /// One asset, "Barrel".
    struct Library;

    impl AssetLibrary for Library {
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
            Ok(AssetFacets::default())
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

    /// Every asset is a grey square.
    struct Grey;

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
        let (tx, rx) = mpsc::channel::<HostJob>();
        thread::spawn(move || {
            let mut ids = SequentialIdGenerator::default();
            let mut document = Document::new(new_scene(&mut ids));
            let mut selection = Selection::default();
            let mut status = String::new();
            for job in rx {
                let target_layer = document.object_layer().ok();
                let mut cx = HostContext {
                    editor: document.editor_mut(),
                    selection: &mut selection,
                    ids: &mut ids,
                    library: &Library,
                    assets: &NoAssets,
                    images: &Grey,
                    target_layer,
                    color: None,
                    status: &mut status,
                };
                job(&mut cx);
            }
        });
        MapSlothMcp::new(Host::new(move |job| tx.send(job).is_ok()))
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
                "add_light",
                "delete_objects",
                "draw_wall",
                "get_map",
                "list_elements",
                "list_objects",
                "place_object",
                "recolor_objects",
                "redo",
                "screenshot",
                "search_assets",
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

    #[tokio::test]
    async fn a_screenshot_is_a_png() {
        let t = tools();
        let shot = t
            .screenshot(Parameters(Screenshot {
                pixels_per_cell: Some(8),
                area: Some([0.0, 0.0, 4.0, 3.0]),
            }))
            .await;
        assert_ne!(shot.is_error, Some(true), "{shot:?}");
        let text = &shot.content[1].as_text().unwrap().text;
        assert!(text.starts_with("32×24 px"), "{text}");
    }
}
