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
    command::MAX_MAP_CELLS,
    door::{Door, DoorKind, DoorState},
    fill::Fill,
    fluid::{Fluid, FluidKind},
    geometry::{Point, Transform},
    id::{DoorId, FillId, FluidId, LayerId, LevelId, LightId, ObjectId, WallId},
    level::LevelInfo,
    light::Light,
    opaque::Opaque,
    scene::{ContentHash, Layer, LayerKind, PlacedObject, Scene},
    terrain::Terrain,
    wall::{Blocking, Wall, closest_on_segment},
};
use mapsloth_plugin_api::{ImportError, Imported, Importer};
use serde_json::Value;

use crate::godot::{bytes, color, points, vector};

/// Reads Dungeondraft maps.
#[derive(Debug, Default, Clone, Copy)]
pub struct DungeondraftImporter;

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
    /// Warnings about assets that were left out.
    fn warn(&self, warnings: &mut Vec<String>) {
        if !self.built_in.is_empty() {
            warnings.push(format!(
                "{} of Dungeondraft's built-in assets were left out (they aren't in any pack)",
                self.built_in.len()
            ));
        }
        if !self.missing.is_empty() {
            warnings.push(format!(
                "{} assets aren't in your library (import their packs first)",
                self.missing.len()
            ));
        }
    }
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
    // Patterns turn by `shape_rotation`, roofs by `rotation`.
    let key = if node.get("shape_rotation").is_some() {
        "shape_rotation"
    } else {
        "rotation"
    };
    let read = |key: &str| node.get(key).and_then(Value::as_str).and_then(vector);
    let position = read("position").unwrap_or_default();
    let scale = read("scale").unwrap_or(Point::new(1.0, 1.0));
    let angle = node
        .get(key)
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

/// Whether a Dungeondraft terrain is the same everywhere (never painted).
fn unpainted(terrain: &Value) -> bool {
    ["splat", "splat2"].iter().all(|key| {
        let weights = terrain
            .get(*key)
            .and_then(Value::as_str)
            .map(bytes)
            .unwrap_or_default();
        let first = weights.get(..4);
        weights.chunks(4).all(|w| Some(w) == first)
    })
}

/// Height of an imported level, in the grid's unit.
const LEVEL_HEIGHT: f64 = 10.0;

/// Words in level names below the ground.
const BELOW_GROUND: [&str; 11] = [
    "underground",
    "cellar",
    "basement",
    "dungeon",
    "sewer",
    "crypt",
    "cave",
    "catacomb",
    "mine",
    "below",
    "under",
];

/// Words in level names of the ground.
const GROUND: [&str; 6] = ["ground", "street", "exterior", "outside", "surface", "main"];

/// Elevations for Dungeondraft levels, which have none (ADR-0044): the
/// level named like the ground (else the first one not named like a
/// cellar) at 0, levels named like cellars below it, the others above it,
/// each in file order.
fn elevations(labels: &[String]) -> Vec<f64> {
    let has = |label: &str, words: &[&str]| {
        let label = label.to_lowercase();
        words.iter().any(|w| label.contains(w))
    };
    let below: Vec<bool> = labels.iter().map(|l| has(l, &BELOW_GROUND)).collect();
    // "Underground" contains "ground": below-ground words win.
    let ground = (0..labels.len())
        .find(|&i| !below[i] && has(&labels[i], &GROUND))
        .or_else(|| below.iter().position(|b| !b))
        .unwrap_or(0);
    let (mut up, mut down) = (0.0, 0.0);
    (0..labels.len())
        .map(|i| {
            if i == ground {
                0.0
            } else if below[i] {
                down -= LEVEL_HEIGHT;
                down
            } else {
                up += LEVEL_HEIGHT;
                up
            }
        })
        .collect()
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
    let levels: Vec<&Value> = level_keys.iter().map(|k| &levels[k.as_str()]).collect();

    let size = Point::new(
        world.get("width").and_then(Value::as_f64).unwrap_or(30.0),
        world.get("height").and_then(Value::as_f64).unwrap_or(20.0),
    );
    // A damaged file could ask for more terrain than fits in memory.
    if !(1.0..=MAX_MAP_CELLS).contains(&size.x) || !(1.0..=MAX_MAP_CELLS).contains(&size.y) {
        return Err(ImportError::Invalid(format!(
            "the map is {} × {} cells (MapSloth maps are 1 to {MAX_MAP_CELLS} cells along each side)",
            size.x, size.y
        )));
    }
    let mut scene = new_scene(ids);
    scene.name = name.to_string();
    scene.size = size;
    let mut assets = Assets {
        library,
        missing: Vec::new(),
        built_in: Vec::new(),
    };
    let several = levels.len() > 1;
    let labels = level_labels(&levels);
    let elevations = elevations(&labels);
    let ground_terrain = elevations
        .iter()
        .position(|e| *e == 0.0)
        .and_then(|g| levels[g].get("terrain"));
    let mut converted = Vec::new();
    let mut left_out = LeftOut::default();
    for (index, level) in levels.iter().enumerate() {
        // Each Dungeondraft level becomes a MapSloth level with its own art.
        let elevation = elevations[index];
        let mut part = level_art(level, size, elevation, ground_terrain, ids, &mut assets);
        // The ground keeps the ground's id (single-level maps stay plain).
        let info = if !several {
            LevelInfo::ground()
        } else {
            LevelInfo {
                id: if elevation == 0.0 {
                    LevelInfo::ground().id
                } else {
                    LevelId(ids.next_id())
                },
                name: labels[index].clone(),
                elevation,
                height: LEVEL_HEIGHT,
            }
        };
        // A single level stays plain (no level sets).
        let on: Vec<LevelId> = if several { vec![info.id] } else { Vec::new() };
        move_map_wide(&mut part, &mut scene, &on);
        let mut art = part.take_current_level();
        art.info = info;
        converted.push(art);
        left_out.count(level);
    }
    // Bottom first; the ground is the current level.
    converted.sort_by(|a, b| a.info.elevation.total_cmp(&b.info.elevation));
    let ground = converted
        .iter()
        .position(|l| l.info.elevation == 0.0)
        .unwrap_or(0);
    let current = converted.remove(ground);
    scene.put_current_level(current);
    scene.other_levels = converted;
    scene.level_index = ground;

    let mut warnings: Vec<String> = stacked_walls(&scene).into_iter().collect();
    left_out.warn(&mut warnings);
    assets.warn(&mut warnings);
    Ok(Imported { scene, warnings })
}

/// The levels' names: their label, else `Level <n>`.
fn level_labels(levels: &[&Value]) -> Vec<String> {
    levels
        .iter()
        .enumerate()
        .map(|(index, level)| {
            level
                .get("label")
                .and_then(Value::as_str)
                .filter(|l| !l.trim().is_empty())
                .map_or_else(|| format!("Level {}", index + 1), str::to_string)
        })
        .collect()
}

/// One Dungeondraft level's art as a scene of its own (map-wide elements
/// still in it).
fn level_art(
    level: &Value,
    size: Point,
    elevation: f64,
    ground_terrain: Option<&Value>,
    ids: &mut dyn IdGenerator,
    assets: &mut Assets,
) -> Scene {
    let mut part = new_scene(ids);
    part.size = size;
    let map = layers(&mut part, level, ids);
    objects(&mut part, level, ids, assets, &map);
    walls(&mut part, level, ids, assets);
    patterns(&mut part, level, ids, assets, &map);
    roofs(&mut part, level, ids, assets, map.roofs);
    // Dungeondraft enables terrain on every level: above the ground, an
    // unpainted one (the same everywhere) or a copy of the ground's is
    // no floor and would cover the levels below it in a VTT.
    let copied = elevation > 0.0
        && (level.get("terrain").is_some_and(unpainted)
            || ground_terrain.is_some_and(|t| level.get("terrain") == Some(t)));
    if !copied {
        terrain(&mut part, level, assets);
    }
    water(&mut part, level, ids);
    lights(&mut part, level, ids);
    part
}

/// Moves `part`'s walls, doors and lights (map-wide, ADR-0032) into
/// `scene`, on levels `on`.
fn move_map_wide(part: &mut Scene, scene: &mut Scene, on: &[LevelId]) {
    for mut w in std::mem::take(&mut part.walls) {
        w.levels = on.to_vec();
        scene.walls.push(w);
    }
    scene.doors.append(&mut part.doors);
    for mut l in std::mem::take(&mut part.lights) {
        l.levels = on.to_vec();
        scene.lights.push(l);
    }
}

/// Dungeondraft maps often stack walls (doors still open through them,
/// but the doubled walls are untidy).
fn stacked_walls(scene: &Scene) -> Option<String> {
    let (mut stacked, mut over_doors) = (0, 0);
    for info in scene.levels() {
        if let Some(view) = level_view(scene, info.id) {
            let found = wall_check::overlaps(&view);
            stacked += found.len();
            over_doors += found.iter().filter(|o| o.blocks_door).count();
        }
    }
    (stacked > 0).then(|| {
        format!(
            "{stacked} walls lie on top of other walls ({over_doors} across doors) – Wall tool: Fix overlaps tidies them"
        )
    })
}

/// What the import doesn't take over yet, counted over the levels.
#[derive(Default)]
struct LeftOut {
    /// Texts, paths and free-standing portals.
    elements: [usize; 3],
    /// Levels with a painted cave.
    caves: usize,
}

impl LeftOut {
    fn count(&mut self, level: &Value) {
        for (slot, key) in ["texts", "paths", "portals"].into_iter().enumerate() {
            self.elements[slot] += level.get(key).and_then(Value::as_array).map_or(0, Vec::len);
        }
        if level
            .get("cave")
            .and_then(|c| c.get("bitmap"))
            .and_then(Value::as_str)
            .is_some_and(|b| bytes(b).iter().any(|v| *v != 0))
        {
            self.caves += 1;
        }
    }

    fn warn(&self, warnings: &mut Vec<String>) {
        for (count, what) in
            self.elements
                .into_iter()
                .zip(["texts", "paths", "free-standing portals"])
        {
            if count > 0 {
                warnings.push(format!("{count} {what} not imported yet"));
            }
        }
        if self.caves > 0 {
            warnings.push("Caves were not imported".into());
        }
    }
}

/// Dungeondraft's layer number from 700 ("Above Walls") on: above wall art.
const ABOVE_WALLS: i64 = 700;

/// A level's Dungeondraft layers as MapSloth layers (ADR-0043).
struct LayerMap {
    /// Dungeondraft layer number → MapSloth layer, ascending.
    numbers: Vec<(i64, LayerId)>,
    /// Where roofs go: above "Above Walls", below "Above Roofs".
    roofs: LayerId,
}

impl LayerMap {
    /// The layer for Dungeondraft layer `n` (the nearest one below it if it
    /// has none).
    fn at(&self, n: i64) -> LayerId {
        self.numbers
            .iter()
            .rev()
            .find(|(k, _)| *k <= n)
            .or_else(|| self.numbers.first())
            .map_or(self.roofs, |(_, id)| *id)
    }
}

fn layer_number(node: &Value, default: i64) -> i64 {
    node.get("layer")
        .and_then(|v| {
            v.as_i64()
                .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
        })
        .unwrap_or(default)
}

/// Replaces `scene`'s layers with the level's Dungeondraft layers in their
/// order and with their names (below 0: Floor; from 700: Overhead), a Roofs
/// layer below "Above Roofs" and a GM layer on top.
fn layers(scene: &mut Scene, level: &Value, ids: &mut dyn IdGenerator) -> LayerMap {
    let mut named: Vec<(i64, String)> = level
        .get("layers")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| Some((k.parse::<i64>().ok()?, v.as_str()?.to_string())))
        .collect();
    let used = ["objects", "patterns"]
        .into_iter()
        .flat_map(|key| {
            level
                .get(key)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
        })
        .map(|node| {
            layer_number(
                node,
                if node.get("points").is_some() {
                    -100
                } else {
                    100
                },
            )
        });
    for n in used {
        if !named.iter().any(|(k, _)| *k == n) {
            named.push((n, format!("Layer {n}")));
        }
    }
    named.sort_by_key(|(n, _)| *n);
    let mut out = Vec::new();
    let mut numbers = Vec::new();
    let roofs = LayerId(ids.next_id());
    let mut roofs_placed = false;
    for (n, name) in named {
        if !roofs_placed && n > ABOVE_WALLS + 100 {
            out.push(Layer::new(roofs, "Roofs", LayerKind::Overhead));
            roofs_placed = true;
        }
        let kind = if n < 0 {
            LayerKind::Raster
        } else if n >= ABOVE_WALLS {
            LayerKind::Overhead
        } else {
            LayerKind::Objects
        };
        let id = LayerId(ids.next_id());
        out.push(Layer::new(id, name, kind));
        numbers.push((n, id));
    }
    if !roofs_placed {
        out.push(Layer::new(roofs, "Roofs", LayerKind::Overhead));
    }
    out.push(Layer::new(LayerId(ids.next_id()), "GM", LayerKind::Gm));
    scene.layers = out;
    LayerMap { numbers, roofs }
}

fn objects(
    scene: &mut Scene,
    level: &Value,
    ids: &mut dyn IdGenerator,
    assets: &mut Assets,
    map: &LayerMap,
) {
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
        let layer = layer_number(o, 100);
        let mask_color = o
            .get("custom_color")
            .and_then(Value::as_str)
            .and_then(color);
        list.push((
            layer,
            PlacedObject {
                id: ObjectId(ids.next_id()),
                layer: map.at(layer),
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
                clip: None,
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
            thickness: None,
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
    let length = b.distance(a);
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
        clip: None,
        opaque: Opaque::default(),
    })
}

fn patterns(
    scene: &mut Scene,
    level: &Value,
    ids: &mut dyn IdGenerator,
    assets: &mut Assets,
    map: &LayerMap,
) {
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
            layer: map.at(layer_number(p, -100)),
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
/// Roofs: a ridge line with a width per side and a tile texture. Each
/// side becomes a fill on the Roofs layer; with Dungeondraft's shading on,
/// the side turned from the sun is darker. Ridge and edge strips aren't
/// drawn yet.
fn roofs(
    scene: &mut Scene,
    level: &Value,
    ids: &mut dyn IdGenerator,
    assets: &mut Assets,
    layer: LayerId,
) {
    let Some(settings) = level.get("roofs") else {
        return;
    };
    let number = |key: &str, default: f64| {
        settings
            .get(key)
            .and_then(|v| {
                v.as_f64()
                    .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
            })
            .unwrap_or(default)
    };
    let shade = settings
        .get("shade")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let contrast = number("shade_contrast", 0.5).clamp(0.0, 1.0);
    let sun = number("sun_direction", 45.0).to_radians();
    let sun = Point::new(sun.cos(), sun.sin());
    for roof in settings
        .get("roofs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(texture) = roof
            .get("texture")
            .and_then(Value::as_str)
            .and_then(|t| assets.find(t))
        else {
            continue;
        };
        let place = node_transform(roof);
        let ridge: Vec<Point> = roof
            .get("points")
            .and_then(Value::as_str)
            .map(points)
            .unwrap_or_default()
            .into_iter()
            .map(|p| cells(place(p)))
            .collect();
        let half =
            roof.get("width").and_then(Value::as_f64).unwrap_or(256.0) / ASSET_PIXELS_PER_CELL;
        if ridge.len() < 2 || half <= 0.0 {
            continue;
        }
        for side in [1.0, -1.0] {
            let edge = offset(&ridge, half * side);
            let mut polygon = ridge.clone();
            polygon.extend(edge.iter().rev());
            // How much this side faces the sun: its mean outward normal.
            let (a, b) = (ridge[0], ridge[ridge.len() - 1]);
            let along = Point::new(b.x - a.x, b.y - a.y);
            let l = along.x.hypot(along.y).max(1e-9);
            let normal = Point::new(-along.y / l * side, along.x / l * side);
            let facing = normal.x * sun.x + normal.y * sun.y;
            let brightness = 1.0 - contrast * 0.8 * (1.0 - facing) / 2.0;
            let tint = (shade && brightness < 0.995).then(|| {
                let v = (brightness * 255.0).round() as u8;
                Color::rgb(v, v, v)
            });
            scene.fills.push(Fill {
                id: FillId(ids.next_id()),
                layer,
                polygon,
                texture: texture.clone(),
                scale: 1.0,
                tint,
                opaque: Opaque::default(),
            });
        }
    }
}

/// `line` moved sideways by `by` (left of its direction when positive),
/// with mitred corners.
fn offset(line: &[Point], by: f64) -> Vec<Point> {
    let normal = |a: Point, b: Point| {
        let l = b.distance(a).max(1e-9);
        Point::new(-(b.y - a.y) / l, (b.x - a.x) / l)
    };
    (0..line.len())
        .map(|i| {
            let before = (i > 0).then(|| normal(line[i - 1], line[i]));
            let after = (i + 1 < line.len()).then(|| normal(line[i], line[i + 1]));
            let n = match (before, after) {
                (Some(a), Some(b)) => {
                    let m = Point::new(a.x + b.x, a.y + b.y);
                    let l = m.x.hypot(m.y).max(1e-9);
                    let m = Point::new(m.x / l, m.y / l);
                    let scale = 1.0 / (m.x * a.x + m.y * a.y).max(0.5);
                    Point::new(m.x * scale, m.y * scale)
                }
                (Some(a), None) | (None, Some(a)) => a,
                (None, None) => Point::new(0.0, 0.0),
            };
            Point::new(line[i].x + n.x * by, line[i].y + n.y * by)
        })
        .collect()
}

/// Terrain slots per Dungeondraft splat map (`splat`, then `splat2`).
const DD_SLOTS: usize = 4;

fn terrain(scene: &mut Scene, level: &Value, assets: &mut Assets) {
    let Some(t) = level.get("terrain") else {
        return;
    };
    if !t.get("enabled").and_then(Value::as_bool).unwrap_or(false) {
        return;
    }
    let splat = |key: &str| {
        t.get(key)
            .and_then(Value::as_str)
            .map(bytes)
            .unwrap_or_default()
    };
    let (dw, dh) = (
        (scene.size.x * 4.0).round() as usize,
        (scene.size.y * 4.0).round() as usize,
    );
    // Four slots per splat map; maps with eight slots have a second one.
    let samples = dw * dh;
    let maps: Vec<Vec<u8>> = ["splat", "splat2"]
        .iter()
        .map(|k| splat(k))
        .take_while(|m| samples > 0 && m.len() >= samples * DD_SLOTS)
        .collect();
    if maps.is_empty() {
        return;
    }
    let mut terrain = Terrain::with_slots(scene.size, maps.len() * DD_SLOTS);
    for (i, slot) in terrain.slots.iter_mut().enumerate() {
        *slot = t
            .get(format!("texture_{}", i + 1))
            .and_then(Value::as_str)
            .and_then(|r| assets.find(r));
    }
    for y in 0..terrain.height {
        for x in 0..terrain.width {
            let (sx, sy) = ((x as usize).min(dw - 1), (y as usize).min(dh - 1));
            let k = (sy * dw + sx) * DD_SLOTS;
            let i = terrain.index(x, y);
            let sample = terrain.sample_mut(i);
            for (m, map) in maps.iter().enumerate() {
                sample[m * DD_SLOTS..(m + 1) * DD_SLOTS].copy_from_slice(&map[k..k + DD_SLOTS]);
            }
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
