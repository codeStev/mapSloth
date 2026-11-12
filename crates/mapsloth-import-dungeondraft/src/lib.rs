//! Driven adapter: imports Dungeondraft maps (`.dungeondraft_map`).
//!
//! The first level becomes the scene: objects, walls with their doors and
//! windows, floor patterns (as fills), terrain, water (as liquids) and
//! lights. Assets are found in the library by their pack path; what isn't
//! imported, or can't be taken over yet (roofs, caves, texts, other
//! levels), is listed as a warning. Dungeondraft uses 256 pixels per cell.

mod godot;

use std::path::Path;

use mapsloth_application::{
    bake::level_view,
    document::new_scene,
    ports::{ASSET_PIXELS_PER_CELL, AssetLibrary, IdGenerator},
    wall_check,
};
use mapsloth_domain::{
    color::{Appearance, Color},
    door::{Door, DoorKind, DoorState},
    fill::Fill,
    fluid::{Fluid, FluidKind},
    geometry::{Point, Transform},
    id::{DoorId, FillId, FluidId, LayerId, LevelId, LightId, ObjectId, WallId},
    level::LevelInfo,
    light::Light,
    opaque::Opaque,
    scene::{ContentHash, LayerKind, PlacedObject, Scene},
    terrain::{SLOTS, Terrain},
    wall::{Blocking, Wall, closest_on_segment},
};
use mapsloth_plugin_api::{ImportError, Imported, Importer};
use serde_json::Value;

use crate::godot::{bytes, color, points, vector};

/// Reads Dungeondraft maps.
#[derive(Debug, Default, Clone, Copy)]
pub struct DungeondraftImporter;

/// Dungeondraft object layers from this one up are drawn above roofs.
const OVERHEAD_LAYER: i64 = 900;

impl Importer for DungeondraftImporter {
    fn name(&self) -> &str {
        "Dungeondraft map"
    }

    fn extension(&self) -> &str {
        "dungeondraft_map"
    }

    fn import(
        &self,
        path: &Path,
        ids: &mut dyn IdGenerator,
        library: &dyn AssetLibrary,
    ) -> Result<Imported, ImportError> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| ImportError::Io(format!("{}: {e}", path.display())))?;
        let map: Value =
            serde_json::from_str(&text).map_err(|e| ImportError::Invalid(e.to_string()))?;
        let name = path.file_stem().map_or_else(
            || "Imported map".into(),
            |s| s.to_string_lossy().into_owned(),
        );
        convert(&map, &name, ids, library)
    }
}

/// Resolves `res://packs/<id>/<path>` asset references, counting misses.
struct Assets<'a> {
    library: &'a dyn AssetLibrary,
    missing: Vec<String>,
    /// References to Dungeondraft's own assets (not in any pack).
    built_in: Vec<String>,
}

impl Assets<'_> {
    fn find(&mut self, reference: &str) -> Option<ContentHash> {
        let Some(rest) = reference.strip_prefix("res://packs/") else {
            if !reference.is_empty() && !self.built_in.iter().any(|b| b == reference) {
                self.built_in.push(reference.to_string());
            }
            return None;
        };
        let (pack, path) = rest.split_once('/')?;
        let found = self.library.find(pack, path).ok().flatten();
        if found.is_none() && !self.missing.iter().any(|m| m == reference) {
            self.missing.push(reference.to_string());
        }
        found
    }

    /// Base size in cells of an asset (1 × 1 if unknown).
    fn size(&self, hash: &ContentHash) -> Point {
        match self.library.asset(hash) {
            Ok(Some(a)) if a.width > 0 && a.height > 0 => Point::new(
                a.width as f64 / ASSET_PIXELS_PER_CELL,
                a.height as f64 / ASSET_PIXELS_PER_CELL,
            ),
            _ => Point::new(1.0, 1.0),
        }
    }
}

fn cells(p: Point) -> Point {
    Point::new(p.x / ASSET_PIXELS_PER_CELL, p.y / ASSET_PIXELS_PER_CELL)
}

/// The placement of a Dungeondraft shape node (patterns, roofs): its
/// points are local to it, moved by `position`, scaled by `scale` and turned
/// by `shape_rotation` (radians), like a Godot `Node2D`.
fn node_transform(node: &Value) -> impl Fn(Point) -> Point {
    let read = |key: &str| node.get(key).and_then(Value::as_str).and_then(vector);
    let position = read("position").unwrap_or_default();
    let scale = read("scale").unwrap_or(Point::new(1.0, 1.0));
    let angle = node
        .get("shape_rotation")
        .and_then(|v| {
            v.as_f64()
                .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
        })
        .unwrap_or(0.0);
    let (sin, cos) = angle.sin_cos();
    move |p: Point| {
        let (x, y) = (p.x * scale.x, p.y * scale.y);
        Point::new(
            position.x + x * cos - y * sin,
            position.y + x * sin + y * cos,
        )
    }
}

fn invalid(what: &str) -> ImportError {
    ImportError::Invalid(format!("missing or unreadable {what}"))
}

/// Converts a parsed Dungeondraft map.
pub fn convert(
    map: &Value,
    name: &str,
    ids: &mut dyn IdGenerator,
    library: &dyn AssetLibrary,
) -> Result<Imported, ImportError> {
    let world = map.get("world").ok_or_else(|| invalid("world"))?;
    let levels = world
        .get("levels")
        .and_then(Value::as_object)
        .ok_or_else(|| invalid("levels"))?;
    let mut level_keys: Vec<&String> = levels.keys().collect();
    level_keys.sort_by_key(|k| k.parse::<i64>().unwrap_or(i64::MAX));
    if level_keys.is_empty() {
        return Err(invalid("levels"));
    }

    let size = Point::new(
        world.get("width").and_then(Value::as_f64).unwrap_or(30.0),
        world.get("height").and_then(Value::as_f64).unwrap_or(20.0),
    );
    let mut scene = new_scene(ids);
    scene.name = name.to_string();
    scene.size = size;
    let mut assets = Assets {
        library,
        missing: Vec::new(),
        built_in: Vec::new(),
    };
    let mut warnings = Vec::new();
    let several = level_keys.len() > 1;
    let mut converted = Vec::new();
    let mut skipped = [0usize; 4];
    let mut caves = 0;
    for (index, key) in level_keys.iter().enumerate() {
        let level = &levels[key.as_str()];
        // Each Dungeondraft level becomes a MapSloth level with its own art.
        let mut part = new_scene(ids);
        part.size = size;
        objects(&mut part, level, ids, &mut assets);
        walls(&mut part, level, ids, &mut assets);
        patterns(&mut part, level, ids, &mut assets);
        terrain(&mut part, level, &mut assets);
        water(&mut part, level, ids);
        lights(&mut part, level, ids);
        let id = if index == 0 {
            LevelInfo::ground().id
        } else {
            LevelId(ids.next_id())
        };
        let label = level
            .get("label")
            .and_then(Value::as_str)
            .filter(|l| !l.trim().is_empty())
            .map_or_else(|| format!("Level {}", index + 1), str::to_string);
        // A single level stays plain (no level sets, default name).
        let on: Vec<LevelId> = if several { vec![id] } else { Vec::new() };
        for mut w in std::mem::take(&mut part.walls) {
            w.levels = on.clone();
            scene.walls.push(w);
        }
        scene.doors.append(&mut part.doors);
        for mut l in std::mem::take(&mut part.lights) {
            l.levels = on.clone();
            scene.lights.push(l);
        }
        let mut art = part.take_current_level();
        art.info = if several {
            LevelInfo {
                id,
                name: label,
                elevation: index as f64 * 10.0,
                height: 10.0,
            }
        } else {
            LevelInfo::ground()
        };
        converted.push(art);

        for (slot, key) in ["roofs", "texts", "paths", "portals"]
            .into_iter()
            .enumerate()
        {
            skipped[slot] += match level.get(key) {
                Some(Value::Array(a)) => a.len(),
                Some(Value::Object(o)) => {
                    o.get("roofs").and_then(Value::as_array).map_or(0, Vec::len)
                }
                _ => 0,
            };
        }
        if level
            .get("cave")
            .and_then(|c| c.get("bitmap"))
            .and_then(Value::as_str)
            .is_some_and(|b| bytes(b).iter().any(|v| *v != 0))
        {
            caves += 1;
        }
    }
    let mut converted = converted.into_iter();
    if let Some(first) = converted.next() {
        scene.put_current_level(first);
    }
    scene.other_levels = converted.collect();
    scene.level_index = 0;

    // Dungeondraft maps often stack walls (doors still open through them,
    // but the doubled walls are untidy).
    let (mut stacked, mut over_doors) = (0, 0);
    for info in scene.levels() {
        if let Some(view) = level_view(&scene, info.id) {
            let found = wall_check::overlaps(&view);
            stacked += found.len();
            over_doors += found.iter().filter(|o| o.blocks_door).count();
        }
    }
    if stacked > 0 {
        warnings.push(format!(
            "{stacked} walls lie on top of other walls ({over_doors} across doors) – Wall tool: Fix overlaps tidies them"
        ));
    }

    for (count, what) in
        skipped
            .into_iter()
            .zip(["roofs", "texts", "paths", "free-standing portals"])
    {
        if count > 0 {
            warnings.push(format!("{count} {what} not imported yet"));
        }
    }
    if caves > 0 {
        warnings.push("Caves were not imported".into());
    }
    if !assets.built_in.is_empty() {
        warnings.push(format!(
            "{} of Dungeondraft's built-in assets were left out (they aren't in any pack)",
            assets.built_in.len()
        ));
    }
    if !assets.missing.is_empty() {
        warnings.push(format!(
            "{} assets aren't in your library (import their packs first)",
            assets.missing.len()
        ));
    }
    Ok(Imported { scene, warnings })
}

fn objects(scene: &mut Scene, level: &Value, ids: &mut dyn IdGenerator, assets: &mut Assets) {
    let layer_of = |kind: LayerKind| scene.layers.iter().find(|l| l.kind == kind).map(|l| l.id);
    let (Some(objects_layer), Some(overhead)) =
        (layer_of(LayerKind::Objects), layer_of(LayerKind::Overhead))
    else {
        return;
    };
    let mut list: Vec<(i64, PlacedObject)> = Vec::new();
    for o in level
        .get("objects")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(asset) = o
            .get("texture")
            .and_then(Value::as_str)
            .and_then(|t| assets.find(t))
        else {
            continue;
        };
        let Some(position) = o.get("position").and_then(Value::as_str).and_then(vector) else {
            continue;
        };
        let scale = o
            .get("scale")
            .and_then(Value::as_str)
            .and_then(vector)
            .unwrap_or(Point::new(1.0, 1.0));
        let layer = o.get("layer").and_then(Value::as_i64).unwrap_or(100);
        let mask_color = o
            .get("custom_color")
            .and_then(Value::as_str)
            .and_then(color);
        list.push((
            layer,
            PlacedObject {
                id: ObjectId(ids.next_id()),
                layer: if layer >= OVERHEAD_LAYER {
                    overhead
                } else {
                    objects_layer
                },
                asset,
                transform: Transform {
                    position: cells(position),
                    rotation: o
                        .get("rotation")
                        .and_then(Value::as_f64)
                        .unwrap_or(0.0)
                        .to_degrees(),
                    scale: Point::new(scale.x.abs(), scale.y.abs()),
                    mirror: o.get("mirror").and_then(Value::as_bool).unwrap_or(false),
                },
                appearance: Appearance {
                    tint: None,
                    mask_color,
                },
                opaque: Opaque::default(),
            },
        ));
    }
    // Dungeondraft draws by layer, then in file order.
    list.sort_by_key(|(layer, _)| *layer);
    scene.objects.extend(list.into_iter().map(|(_, o)| o));
}

fn walls(scene: &mut Scene, level: &Value, ids: &mut dyn IdGenerator, assets: &mut Assets) {
    for w in level
        .get("walls")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(mut pts) = w.get("points").and_then(Value::as_str).map(points) else {
            continue;
        };
        if w.get("loop").and_then(Value::as_bool).unwrap_or(false)
            && let Some(first) = pts.first().copied()
        {
            pts.push(first);
        }
        let pts: Vec<Point> = pts.into_iter().map(cells).collect();
        if pts.len() < 2 {
            continue;
        }
        let wall_id = WallId(ids.next_id());
        let objects_layer = scene
            .layers
            .iter()
            .find(|l| l.kind == LayerKind::Objects)
            .map(|l| l.id);
        for p in w
            .get("portals")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(door) = door(p, &pts, wall_id, ids, assets) {
                scene.doors.push(door);
                // Dungeondraft draws the portal's texture in the wall's gap.
                if let Some(art) = objects_layer.and_then(|l| door_art(p, &pts, l, ids, assets)) {
                    scene.objects.push(art);
                }
            }
        }
        // Walls are drawn with their texture (ADR-0042).
        let style = w
            .get("texture")
            .and_then(Value::as_str)
            .and_then(|t| assets.find(t));
        scene.walls.push(Wall {
            id: wall_id,
            points: pts,
            blocks: Blocking::WALL,
            levels: Vec::new(),
            style,
            opaque: Opaque::default(),
        });
    }
}

/// A portal in a wall: placed on the wall segment nearest to it, as wide
/// as its texture.
fn door(
    p: &Value,
    pts: &[Point],
    wall: WallId,
    ids: &mut dyn IdGenerator,
    assets: &mut Assets,
) -> Option<Door> {
    let center = cells(p.get("position").and_then(Value::as_str).and_then(vector)?);
    let (segment, (a, b)) = pts
        .windows(2)
        .map(|w| (w[0], w[1]))
        .enumerate()
        .min_by(|x, y| {
            let d = |(a, b): (Point, Point)| closest_on_segment(center, a, b).1;
            d(x.1).total_cmp(&d(y.1))
        })?;
    let length = (b.x - a.x).hypot(b.y - a.y);
    if length <= 0.0 {
        return None;
    }
    let texture = p.get("texture").and_then(Value::as_str).unwrap_or_default();
    let width = assets
        .find(texture)
        .map_or(1.0, |h| assets.size(&h).x)
        .max(0.25);
    let t = ((center.x - a.x) * (b.x - a.x) + (center.y - a.y) * (b.y - a.y)) / (length * length);
    let half = width / length / 2.0;
    let (s0, s1) = ((t - half).max(0.0), (t + half).min(1.0));
    if s1 <= s0 {
        return None;
    }
    Some(Door {
        id: DoorId(ids.next_id()),
        wall,
        segment,
        span: (s0, s1),
        kind: if texture.to_lowercase().contains("window") {
            DoorKind::Window
        } else {
            DoorKind::Door
        },
        state: if p.get("closed").and_then(Value::as_bool).unwrap_or(true) {
            DoorState::Closed
        } else {
            DoorState::Open
        },
        opaque: Opaque::default(),
    })
}

/// The image of a portal in a wall: its texture centred on the wall
/// segment nearest to it, turned along that segment.
fn door_art(
    p: &Value,
    pts: &[Point],
    layer: LayerId,
    ids: &mut dyn IdGenerator,
    assets: &mut Assets,
) -> Option<PlacedObject> {
    let asset = p
        .get("texture")
        .and_then(Value::as_str)
        .and_then(|t| assets.find(t))?;
    let center = cells(p.get("position").and_then(Value::as_str).and_then(vector)?);
    let (q, a, b) = pts
        .windows(2)
        .map(|w| (closest_on_segment(center, w[0], w[1]), w[0], w[1]))
        .min_by(|x, y| x.0.1.total_cmp(&y.0.1))
        .map(|((q, _), a, b)| (q, a, b))?;
    Some(PlacedObject {
        id: ObjectId(ids.next_id()),
        layer,
        asset,
        transform: Transform {
            position: q,
            rotation: (b.y - a.y).atan2(b.x - a.x).to_degrees(),
            scale: Point::new(1.0, 1.0),
            mirror: false,
        },
        appearance: Appearance::default(),
        opaque: Opaque::default(),
    })
}

fn patterns(scene: &mut Scene, level: &Value, ids: &mut dyn IdGenerator, assets: &mut Assets) {
    let Some(floor) = scene
        .layers
        .iter()
        .find(|l| l.kind == LayerKind::Raster)
        .map(|l| l.id)
    else {
        return;
    };
    for p in level
        .get("patterns")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(texture) = p
            .get("texture")
            .and_then(Value::as_str)
            .and_then(|t| assets.find(t))
        else {
            continue;
        };
        let place = node_transform(p);
        let polygon: Vec<Point> = p
            .get("points")
            .and_then(Value::as_str)
            .map(points)
            .unwrap_or_default()
            .into_iter()
            .map(|q| cells(place(q)))
            .collect();
        if polygon.len() < 3 {
            continue;
        }
        let tint = p
            .get("color")
            .and_then(Value::as_str)
            .and_then(color)
            .filter(|c| *c != Color::rgb(255, 255, 255));
        scene.fills.push(Fill {
            id: FillId(ids.next_id()),
            layer: floor,
            polygon,
            texture,
            scale: 1.0,
            tint,
            opaque: Opaque::default(),
        });
    }
}

/// Dungeondraft's splat has 4 × 4 samples per cell at cell-centered
/// positions; MapSloth's terrain samples the cell corners, so each sample
/// takes the nearest Dungeondraft sample.
fn terrain(scene: &mut Scene, level: &Value, assets: &mut Assets) {
    let Some(t) = level.get("terrain") else {
        return;
    };
    if !t.get("enabled").and_then(Value::as_bool).unwrap_or(false) {
        return;
    }
    let splat = t
        .get("splat")
        .and_then(Value::as_str)
        .map(bytes)
        .unwrap_or_default();
    let (dw, dh) = (
        (scene.size.x * 4.0).round() as usize,
        (scene.size.y * 4.0).round() as usize,
    );
    if dw == 0 || dh == 0 || splat.len() < dw * dh * SLOTS {
        return;
    }
    let mut terrain = Terrain::new(scene.size);
    for (i, slot) in terrain.slots.iter_mut().enumerate() {
        *slot = t
            .get(format!("texture_{}", i + 1))
            .and_then(Value::as_str)
            .and_then(|r| assets.find(r));
    }
    for y in 0..terrain.height {
        for x in 0..terrain.width {
            let (sx, sy) = ((x as usize).min(dw - 1), (y as usize).min(dh - 1));
            let k = (sy * dw + sx) * SLOTS;
            let i = terrain.index(x, y);
            terrain.weights[i] = [splat[k], splat[k + 1], splat[k + 2], splat[k + 3]];
        }
    }
    if terrain.is_used() {
        scene.terrain = Some(terrain);
    }
}

/// Water is a tree: the root's children are pools, their children islands.
fn water(scene: &mut Scene, level: &Value, ids: &mut dyn IdGenerator) {
    let Some(tree) = level.get("water").and_then(|w| w.get("tree")) else {
        return;
    };
    let ring = |node: &Value| -> Vec<Point> {
        node.get("polygon")
            .and_then(Value::as_str)
            .map(points)
            .unwrap_or_default()
            .into_iter()
            .map(cells)
            .collect()
    };
    let children = |node: &Value| {
        node.get("children")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    for pool in children(tree) {
        let polygon = ring(&pool);
        if polygon.len() < 3 {
            continue;
        }
        let holes = children(&pool)
            .iter()
            .map(ring)
            .filter(|h| h.len() >= 3)
            .collect();
        scene.fluids.push(Fluid {
            id: FluidId(ids.next_id()),
            kind: FluidKind::Water,
            polygon,
            holes,
            depth: 1.5,
            flow: None,
            gameplay: FluidKind::Water.default_gameplay(),
            opaque: Opaque::default(),
        });
    }
}

fn lights(scene: &mut Scene, level: &Value, ids: &mut dyn IdGenerator) {
    for l in level
        .get("lights")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(position) = l.get("position").and_then(Value::as_str).and_then(vector) else {
            continue;
        };
        let range = l.get("range").and_then(Value::as_f64).unwrap_or(5.0);
        let mut light = Light::torch(LightId(ids.next_id()), cells(position));
        // Dungeondraft's range is where its light fades out; only a small
        // core is really bright.
        light.dim = range;
        light.bright = range / 4.0;
        light.intensity = l
            .get("intensity")
            .and_then(Value::as_f64)
            .unwrap_or(1.0)
            .clamp(0.0, 1.0);
        if let Some(c) = l.get("color").and_then(Value::as_str).and_then(color) {
            light.color = c;
        }
        scene.lights.push(light);
    }
}

#[cfg(test)]
mod tests;
