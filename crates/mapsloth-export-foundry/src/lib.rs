//! Driven adapter: Foundry VTT exporter (ADR-0027).
//!
//! Writes scene data for Foundry's "Import Data" (`<name>.json`) and the
//! baked background next to it (`<name>.png`). Walls become wall documents
//! per segment (door spans become door walls), lights become ambient
//! lights. Coordinates are pixels; light radii are in the grid's units.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use image::{ImageFormat, RgbaImage};
use mapsloth_application::{
    bake::{Baked, LevelBake, drawn_shapes, level_view},
    doors, levels,
};
use mapsloth_domain::{
    door::{Door, DoorKind, DoorState},
    fluid::FluidKind,
    geometry::{Point, Rect},
    id::LevelId,
    level::LevelInfo,
    portal::{Portal, Target, Trigger},
    scene::{DistanceUnit, GridKind, Scene},
    wall::{Block, Blocking},
};
use mapsloth_plugin_api::{ExportError, Exporter, level_path};
use serde_json::{Value, json};

/// Writes Foundry VTT scene data and its background image.
#[derive(Debug, Default, Clone, Copy)]
pub struct FoundryExporter;

impl Exporter for FoundryExporter {
    fn name(&self) -> &str {
        "Foundry VTT scene"
    }

    fn extension(&self) -> &str {
        "json"
    }

    /// One Foundry v14 scene with a level per MapSloth level; each level's
    /// background and foreground images are written next to the JSON.
    fn export(&self, scene: &Scene, levels: &[LevelBake], path: &Path) -> Result<(), ExportError> {
        let mut images = Vec::with_capacity(levels.len());
        for (i, level) in levels.iter().enumerate() {
            let background = level_path(&path.with_extension("png"), levels, i);
            let foreground = level
                .foreground
                .as_ref()
                .map(|baked| {
                    let file = foreground_path(&background);
                    save_png(baked, &file).map(|()| image_src(&file))
                })
                .transpose()?;
            save_png(&level.baked, &background)?;
            images.push(LevelImages {
                background: image_src(&background),
                foreground,
            });
        }
        let document = foundry(scene, levels, &images);
        let text = serde_json::to_string_pretty(&document)
            .map_err(|e| ExportError::Encode(e.to_string()))?;
        std::fs::write(path, text).map_err(|e| ExportError::Io(format!("{}: {e}", path.display())))
    }

    /// Levels as Foundry draws them: roofs above tokens, upper floors
    /// transparent (ADR-0044).
    fn split_overhead(&self) -> bool {
        true
    }
}

/// A level's image files, as paths in Foundry's user data (see
/// [`image_src`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LevelImages {
    /// Drawn below tokens.
    pub background: String,
    /// Drawn above tokens (roofs, canopies), if the level has such art.
    pub foreground: Option<String>,
}

fn save_png(baked: &Baked, path: &Path) -> Result<(), ExportError> {
    RgbaImage::from_raw(
        baked.image.width,
        baked.image.height,
        baked.image.rgba.clone(),
    )
    .ok_or_else(|| ExportError::Encode("image size doesn't match its pixels".into()))?
    .save_with_format(path, ImageFormat::Png)
    .map_err(|e| ExportError::Io(format!("{}: {e}", path.display())))
}

/// Where exports go in Foundry's user data: the export folder is copied
/// into `Data/mapsloth/` as it is (e.g. `Data/mapsloth/village/`).
pub const DATA_FOLDER: &str = "mapsloth";

/// The path Foundry finds image `path` at once its export folder is copied
/// into `Data/mapsloth/`: `mapsloth/<export folder>/<file>`.
fn image_src(path: &Path) -> String {
    let file = path
        .file_name()
        .map_or_else(|| "map.png".into(), |n| n.to_string_lossy().into_owned());
    match path.parent().and_then(Path::file_name) {
        Some(folder) => format!("{DATA_FOLDER}/{}/{file}", folder.to_string_lossy()),
        None => file,
    }
}

/// `map-1-ground.png` → `map-1-ground-foreground.png`.
fn foreground_path(background: &Path) -> PathBuf {
    let stem = background
        .file_stem()
        .map_or_else(|| "map".into(), |s| s.to_string_lossy().into_owned());
    background.with_file_name(format!("{stem}-foreground.png"))
}

/// Foundry's sense levels: none 0, limited 10, normal 20.
fn sense(block: Block) -> u8 {
    match block {
        Block::None => 0,
        Block::Limited => 10,
        Block::Full => 20,
    }
}

/// Foundry movement: none 0, normal 20 (no "limited").
fn movement(block: Block) -> u8 {
    if block == Block::None { 0 } else { 20 }
}

/// One wall document from `a` to `b` (pixels).
fn wall(a: Point, b: Point, blocks: Blocking, door: Option<&Door>) -> Value {
    let (mut blocks, mut door_type, mut door_state) = (blocks, 0, 0);
    if let Some(d) = door {
        match d.kind {
            // A window blocks movement but lets sight and light through.
            DoorKind::Window => {
                blocks = Blocking {
                    movement: Block::Full,
                    sight: Block::None,
                    light: Block::None,
                    sound: Block::Limited,
                };
            }
            DoorKind::Secret => door_type = 2,
            DoorKind::Door | DoorKind::Portcullis | DoorKind::Gate => door_type = 1,
        }
        if door_type != 0 {
            door_state = match d.state {
                DoorState::Closed => 0,
                DoorState::Open => 1,
                DoorState::Locked | DoorState::Jammed => 2,
            };
        }
    }
    json!({
        "c": [a.x.round(), a.y.round(), b.x.round(), b.y.round()],
        "move": movement(blocks.movement),
        "sight": sense(blocks.sight),
        "light": sense(blocks.light),
        "sound": sense(blocks.sound),
        "door": door_type,
        "ds": door_state,
        "dir": 0,
    })
}

/// What tokens stand on, per level that lies above another on its side of
/// the ground (ADR-0052): the drawn parts of its bake (floors, roofs, any
/// art) become a Define Surface region at the top of the band below, on
/// the level below and every level from this one up on that side; their
/// edges become walls blocking only movement on this level, so tokens
/// can't walk into the air.
fn surfaces(
    levels: &[LevelBake],
    size: Point,
    px: impl Fn(Point) -> Point,
) -> (Vec<Value>, Vec<(Point, Point, String)>) {
    let infos: Vec<&LevelInfo> = levels.iter().map(|l| &l.info).collect();
    let (mut regions, mut edges) = (Vec::new(), Vec::new());
    for level in levels {
        let lower = levels::looks_down_on(&infos, &level.info);
        let Some(below) = lower.last() else {
            continue;
        };
        let shapes = drawn_shapes(&level.baked, size);
        if shapes.is_empty() {
            continue;
        }
        let id = level_doc_id(level.info.id);
        let ring = |r: &[Point], hole: bool| {
            let points: Vec<f64> = r
                .iter()
                .flat_map(|p| {
                    let q = px(*p);
                    [q.x.round(), q.y.round()]
                })
                .collect();
            json!({ "type": "polygon", "points": points, "hole": hole })
        };
        let mut region_shapes = Vec::new();
        for (outline, holes) in &shapes {
            region_shapes.push(ring(outline, false));
            region_shapes.extend(holes.iter().map(|h| ring(h, true)));
            for r in std::iter::once(outline).chain(holes) {
                for k in 0..r.len() {
                    edges.push((r[k], r[(k + 1) % r.len()], id.clone()));
                }
            }
        }
        let on: Vec<String> = std::iter::once(below.id)
            .chain(
                infos
                    .iter()
                    .filter(|l| {
                        levels::below_ground(l) == levels::below_ground(&level.info)
                            && l.elevation >= level.info.elevation
                    })
                    .map(|l| l.id),
            )
            .map(level_doc_id)
            .collect();
        regions.push(json!({
            "_id": format!("{:016x}", (level.info.id.0 as u64) ^ SURFACE_ID),
            "name": format!("Floor of {}", level.info.name),
            "color": "#c128cc",
            "shapes": region_shapes,
            "elevation": {
                "bottom": below.elevation,
                "top": level.info.elevation,
                "topInclusive": false,
            },
            "levels": on,
            "behaviors": [{
                "name": "Define Surface",
                "type": "defineSurface",
                "system": {
                    "placement": "top",
                    "light": true,
                    "move": true,
                    "sight": true,
                    "sound": true,
                    "occlusion": true,
                    "exposure": true,
                    "culling": false,
                },
                "disabled": false,
            }],
        }));
    }
    (regions, edges)
}

/// Mixed into a level's id for its surface region's id.
const SURFACE_ID: u64 = 0x5355_5246_4143_4500;

/// The levels shown from `level` (ADR-0052): the ones below it on its
/// side of the ground, seen where it is see-through. Levels above the
/// ground never show the underground, and no level shows the ones above.
fn visible_from(levels: &[LevelBake], level: &LevelBake) -> Vec<String> {
    let infos: Vec<&LevelInfo> = levels.iter().map(|l| &l.info).collect();
    levels::looks_down_on(&infos, &level.info)
        .into_iter()
        .map(|l| level_doc_id(l.id))
        .collect()
}

/// The level a scene opens on: the ground (elevation 0), else the lowest
/// one above it, else the first.
fn initial_level(levels: &[LevelBake]) -> Option<&LevelBake> {
    levels
        .iter()
        .filter(|l| l.info.elevation >= 0.0)
        .min_by(|a, b| a.info.elevation.total_cmp(&b.info.elevation))
        .or_else(|| levels.first())
}

/// Foundry document id (16 alphanumerics) of a level.
fn level_doc_id(id: LevelId) -> String {
    format!("{:016x}", id.0 as u64)
}

/// Foundry document id (16 hex digits) of a MapSloth id.
fn doc_id(id: u128) -> String {
    format!("{:016x}", id as u64)
}

/// Portals as regions (Foundry v14): stairs with both ends at the same spot
/// on two levels become one Change Level region on both; other same-map
/// links become Teleport Token regions pointing at each other; links to
/// other maps are regions whose flags name the target.
fn portal_regions(
    scene: &Scene,
    levels: &[LevelBake],
    scene_id: &str,
    px: impl Fn(Point) -> Point,
    on: impl Fn(&[LevelId]) -> Vec<String>,
) -> Vec<Value> {
    let shape = |r: Rect| {
        let (a, b) = (px(r.min), px(r.max));
        json!({ "type": "rectangle", "x": a.x.round(), "y": a.y.round(),
                "width": (b.x - a.x).round(), "height": (b.y - a.y).round(),
                "rotation": 0, "hole": false })
    };
    let info = |id: LevelId| levels.iter().map(|l| &l.info).find(|i| i.id == id);
    let behavior = |p: &Portal, kind: &str, system: Value| {
        json!({ "name": p.label, "type": kind, "system": system,
                // Only the GM moves tokens: off until switched on.
                "disabled": !p.active || p.trigger == Trigger::Gm })
    };
    let teleport = |p: &Portal, to: &str| {
        behavior(
            p,
            "teleportToken",
            json!({
                "destinations": [format!("Scene.{scene_id}.Region.{to}")],
                "choice": p.trigger == Trigger::Interact,
            }),
        )
    };
    let mut out = Vec::new();
    for p in &scene.portals {
        let start = doc_id(p.anchor.id.0);
        let mut region = |id: &str,
                          name: &str,
                          rect: Rect,
                          on_levels: Vec<String>,
                          behaviors: Vec<Value>,
                          flags: Value| {
            out.push(
                json!({ "_id": id, "name": name, "color": "#9b59b6", "shapes": [shape(rect)],
                             "levels": on_levels, "behaviors": behaviors,
                             "flags": { "mapsloth": flags } }),
            );
        };
        match &p.target {
            Target::Here(a) => {
                let start_levels = on(&p.levels);
                let target_levels = a.level.map_or_else(|| start_levels.clone(), |l| on(&[l]));
                let same_spot = (a.rect.min.x - p.anchor.rect.min.x).abs() < 1e-6
                    && (a.rect.min.y - p.anchor.rect.min.y).abs() < 1e-6
                    && (a.rect.max.x - p.anchor.rect.max.x).abs() < 1e-6
                    && (a.rect.max.y - p.anchor.rect.max.y).abs() < 1e-6;
                let ends = || p.levels.iter().copied().chain(a.level).filter_map(info);
                let below = ends().min_by(|x, y| x.elevation.total_cmp(&y.elevation));
                let above = ends().max_by(|x, y| x.elevation.total_cmp(&y.elevation));
                if let (Some(_), true, true) = (a.level, same_spot, p.bidirectional) {
                    // Stairs: one region on both levels, from the lower one's
                    // bottom to the upper one's top (like Foundry's demo).
                    let mut both = start_levels;
                    for l in target_levels {
                        if !both.contains(&l) {
                            both.push(l);
                        }
                    }
                    let flags = json!({ "portal": doc_id(p.id.0) });
                    region(
                        &start,
                        &p.label,
                        p.anchor.rect,
                        both,
                        vec![behavior(p, "changeLevel", json!({}))],
                        flags,
                    );
                    if let (Some(b), Some(t), Some(last)) = (below, above, out.last_mut()) {
                        last["elevation"] = json!({
                            "bottom": b.elevation,
                            "top": t.elevation + t.height,
                            "topInclusive": false,
                        });
                    }
                } else {
                    let end = doc_id(a.id.0);
                    region(
                        &start,
                        &p.label,
                        p.anchor.rect,
                        start_levels,
                        vec![teleport(p, &end)],
                        json!({ "portal": doc_id(p.id.0) }),
                    );
                    let back = if p.bidirectional {
                        vec![teleport(p, &start)]
                    } else {
                        Vec::new()
                    };
                    region(
                        &end,
                        &format!("{} (target)", p.label),
                        a.rect,
                        target_levels,
                        back,
                        json!({ "portal": doc_id(p.id.0) }),
                    );
                }
            }
            Target::Elsewhere { label, file, .. } => {
                region(
                    &start,
                    &p.label,
                    p.anchor.rect,
                    on(&p.levels),
                    Vec::new(),
                    json!({ "portal": doc_id(p.id.0), "leadsTo": label, "file": file }),
                );
            }
            Target::None => {
                region(
                    &start,
                    &p.label,
                    p.anchor.rect,
                    on(&p.levels),
                    Vec::new(),
                    json!({ "portal": doc_id(p.id.0) }),
                );
            }
        }
    }
    out
}

/// The Foundry core version the scene data is written for (Scene Levels,
/// as in Foundry's own v14 demo scene).
pub const FOUNDRY_CORE_VERSION: &str = "14.362";

/// The scene data for `scene`: one Foundry level per baked level (`images`
/// are their file paths), walls, lights and regions with their levels.
pub fn foundry(scene: &Scene, levels: &[LevelBake], images: &[LevelImages]) -> Value {
    let Some(first) = levels.first() else {
        return Value::Null;
    };
    let baked = &first.baked;
    let ppc = baked.pixels_per_cell as f64;
    let px = |p: Point| Point::new(p.x * ppc, p.y * ppc);
    let all: Vec<String> = levels.iter().map(|l| level_doc_id(l.info.id)).collect();
    // An empty level set means every level.
    let on = |set: &[LevelId]| -> Vec<String> {
        if set.is_empty() {
            all.clone()
        } else {
            set.iter().map(|id| level_doc_id(*id)).collect()
        }
    };
    let foundry_levels: Vec<Value> = levels
        .iter()
        .zip(images)
        .enumerate()
        .map(|(i, (l, image))| {
            json!({
                "_id": level_doc_id(l.info.id),
                "name": l.info.name,
                "elevation": { "bottom": l.info.elevation, "top": l.info.elevation + l.info.height },
                "background": { "src": image.background },
                "foreground": { "src": image.foreground },
                "visibility": { "levels": visible_from(levels, l) },
                "sort": i,
            })
        })
        .collect();
    let mut walls: Vec<Value> = Vec::new();
    // Plain walls already written (by their ends and levels): the other
    // room's copy of a shared wall isn't written twice.
    let mut written = HashSet::new();
    let mut push_wall = |mut doc: Value, levels: &[String]| {
        if doc["door"] == 0 {
            let c: Vec<i64> = (0..4)
                .map(|i| doc["c"][i].as_f64().unwrap_or(0.0) as i64)
                .collect();
            let ends = if (c[0], c[1]) <= (c[2], c[3]) {
                (c[0], c[1], c[2], c[3])
            } else {
                (c[2], c[3], c[0], c[1])
            };
            if c[0..2] == c[2..4] || !written.insert((ends, levels.to_vec())) {
                return;
            }
        }
        doc["levels"] = json!(levels);
        walls.push(doc);
    };
    for w in &scene.walls {
        let wall_levels = on(&w.levels);
        for (i, (a, b)) in w.segments().enumerate() {
            let at = |t: f64| px(Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t));
            let mut start = 0.0;
            // Doors of walls lying on this one only leave a gap: their own
            // wall carries the door.
            for gap in doors::gaps(scene, w, i) {
                let (g0, g1) = gap.span;
                if g1 <= start {
                    continue;
                }
                if g0 > start {
                    push_wall(wall(at(start), at(g0), w.blocks, None), &wall_levels);
                }
                if gap.own {
                    let from = g0.max(start);
                    push_wall(
                        wall(at(from), at(g1), w.blocks, Some(gap.door)),
                        &wall_levels,
                    );
                }
                start = g1;
            }
            if start < 1.0 {
                push_wall(wall(at(start), at(1.0), w.blocks, None), &wall_levels);
            }
        }
    }
    let distance = scene.grid.cell_size;
    let lights: Vec<Value> = scene
        .lights
        .iter()
        .map(|l| {
            let p = px(l.position);
            json!({
                "levels": on(&l.levels),
                "x": p.x.round(),
                "y": p.y.round(),
                "hidden": !l.on,
                "config": {
                    "bright": l.bright * distance,
                    "dim": l.dim * distance,
                    "color": format!("#{:02x}{:02x}{:02x}", l.color.r, l.color.g, l.color.b),
                    "alpha": (l.intensity * 0.5).clamp(0.0, 1.0),
                },
            })
        })
        .collect();
    // Liquids are art: each level's own become regions on that level.
    let views: Vec<(String, Scene)> = levels
        .iter()
        .filter_map(|l| Some((level_doc_id(l.info.id), level_view(scene, l.info.id)?)))
        .collect();
    let mut regions: Vec<Value> = views
        .iter()
        .flat_map(|(level, view)| view.fluids.iter().map(move |f| (level, f)))
        .map(|(level, f)| {
            let ring = |r: &[Point], hole: bool| {
                let points: Vec<f64> = r
                    .iter()
                    .flat_map(|p| {
                        let q = px(*p);
                        [q.x.round(), q.y.round()]
                    })
                    .collect();
                json!({ "type": "polygon", "points": points, "hole": hole })
            };
            let (name, color) = match &f.kind {
                FluidKind::Water => ("Water".to_string(), "#3a7bb0"),
                FluidKind::Lava => ("Lava".to_string(), "#e0521a"),
                FluidKind::Swamp => ("Swamp".to_string(), "#5c6b33"),
                FluidKind::Acid => ("Acid".to_string(), "#8fe03a"),
                FluidKind::Custom(n) => (n.clone(), "#3a7bb0"),
            };
            let shapes: Vec<Value> = std::iter::once(ring(&f.polygon, false))
                .chain(f.holes.iter().map(|h| ring(h, true)))
                .collect();
            json!({
                "name": name,
                "color": color,
                "shapes": shapes,
                "levels": [level],
                "flags": { "mapsloth": {
                    "gameplay": f.gameplay,
                    "depth": f.depth,
                    "flow": f.flow.as_ref().map(|fl| json!({
                        "dir": [fl.direction.x, fl.direction.y],
                        "speed": fl.speed,
                    })),
                } },
            })
        })
        .collect();
    let (floors, edges) = surfaces(levels, scene.size, px);
    regions.extend(floors);
    // Edges of what tokens stand on block only movement, on that level.
    for (a, b, level) in edges {
        push_wall(wall(px(a), px(b), Blocking::INVISIBLE, None), &[level]);
    }
    let scene_id = doc_id(scene.id.0);
    regions.extend(portal_regions(scene, levels, &scene_id, px, on));
    json!({
        "name": scene.name,
        "width": baked.image.width,
        "height": baked.image.height,
        "padding": 0,
        // Each level has its own images (like Foundry's demo). No scene
        // `background` key: v14 takes one as a pre-levels scene and migrates
        // it into a single empty level, dropping ours.
        "levels": foundry_levels,
        "initialLevel": initial_level(levels).map(|l| level_doc_id(l.info.id)),
        "grid": {
            // Foundry: gridless 0, square 1, odd-r rows 2, odd-q columns 4.
            "type": match scene.grid.kind {
                GridKind::None => 0,
                GridKind::Square => 1,
                GridKind::HexRow => 2,
                GridKind::HexColumn => 4,
            },
            "size": baked.pixels_per_cell,
            "distance": distance,
            "units": match &scene.grid.unit {
                DistanceUnit::Feet => "ft".to_string(),
                DistanceUnit::Meters => "m".to_string(),
                DistanceUnit::Other(u) => u.clone(),
            },
        },
        "_id": scene_id,
        "tokenVision": true,
        // Lights only show where the scene is dark (0 = midday, 1 = midnight).
        "environment": {
            "darknessLevel": scene.darkness,
            "globalLight": { "enabled": false },
        },
        "walls": walls,
        "lights": lights,
        "regions": regions,
        // Marks the data as v14, so importing it runs no migration from
        // older versions (which would rebuild the levels).
        "_stats": { "coreVersion": FOUNDRY_CORE_VERSION },
    })
}

#[cfg(test)]
mod tests {
    use mapsloth_application::{bake::Baked, ports::DecodedImage, testing::assert_golden};
    use mapsloth_domain::{
        fluid::Fluid,
        id::{AnchorId, DoorId, FluidId, LightId, PortalId, SceneId, WallId},
        level::LevelInfo,
        light::Light,
        opaque::Opaque,
        portal::Anchor,
        scene::Grid,
        wall::Wall,
    };

    use super::*;

    fn one(baked: Baked) -> Vec<LevelBake> {
        vec![LevelBake {
            info: LevelInfo::ground(),
            baked,
            foreground: None,
        }]
    }

    /// Levels with these background images and no foregrounds.
    fn named(files: &[&str]) -> Vec<LevelImages> {
        files
            .iter()
            .map(|f| LevelImages {
                background: (*f).into(),
                foreground: None,
            })
            .collect()
    }

    fn images() -> Vec<LevelImages> {
        vec![LevelImages {
            background: "crypt.png".into(),
            foreground: None,
        }]
    }

    fn baked() -> Baked {
        Baked {
            image: DecodedImage {
                width: 1000,
                height: 800,
                rgba: Vec::new(),
            },
            pixels_per_cell: 100,
            missing: Vec::new(),
        }
    }

    fn scene() -> Scene {
        let mut s = Scene::new(
            SceneId(1),
            "Crypt",
            Grid::default(),
            Point::new(10.0, 8.0),
            vec![],
        );
        s.walls.push(Wall {
            id: WallId(1),
            points: vec![Point::new(0.0, 0.0), Point::new(4.0, 0.0)],
            blocks: Blocking::TERRAIN,
            levels: Vec::new(),
            style: None,
            thickness: None,
            opaque: Opaque::default(),
        });
        for (id, span, kind, state) in [
            (1, (0.25, 0.5), DoorKind::Secret, DoorState::Locked),
            (2, (0.75, 1.0), DoorKind::Window, DoorState::Closed),
        ] {
            s.doors.push(Door {
                id: DoorId(id),
                wall: WallId(1),
                segment: 0,
                span,
                kind,
                state,
                opaque: Opaque::default(),
            });
        }
        s.lights
            .push(Light::torch(LightId(1), Point::new(2.0, 2.0)));
        s
    }

    /// The whole scene document, against `tests/golden/foundry-scene.json`
    /// (docs/testing-strategy.md, "Export").
    #[test]
    fn the_scene_document_matches_the_golden_file() {
        let mut s = scene();
        s.fluids.push(Fluid {
            id: FluidId(1),
            kind: FluidKind::Water,
            polygon: vec![
                Point::new(6.0, 4.0),
                Point::new(9.0, 4.0),
                Point::new(9.0, 7.0),
            ],
            holes: Vec::new(),
            depth: 1.0,
            flow: None,
            gameplay: FluidKind::Water.default_gameplay(),
            opaque: Opaque::default(),
        });
        let doc = foundry(&s, &one(baked()), &images());
        let text = serde_json::to_string_pretty(&doc).unwrap() + "\n";
        assert_golden(Path::new("tests/golden/foundry-scene.json"), &text);
    }

    #[test]
    fn walls_are_split_into_door_and_window_pieces() {
        let doc = foundry(&scene(), &one(baked()), &images());
        let walls = doc["walls"].as_array().unwrap();
        assert_eq!(walls.len(), 4, "wall, secret door, wall, window");
        assert_eq!(walls[0]["c"], json!([0.0, 0.0, 100.0, 0.0]));
        assert_eq!(walls[0]["sight"], 10, "terrain wall: limited sight");
        assert_eq!(
            (walls[1]["door"].clone(), walls[1]["ds"].clone()),
            (json!(2), json!(2))
        );
        assert_eq!(walls[3]["sight"], 0, "windows let sight through");
        assert_eq!(walls[3]["move"], 20);
        assert_eq!(walls[3]["door"], 0);
    }

    #[test]
    fn a_doubled_wall_gets_the_gap_but_not_a_second_door() {
        let mut s = scene();
        s.walls.push(Wall {
            id: WallId(2),
            points: vec![Point::new(4.0, 0.0), Point::new(0.0, 0.0)],
            blocks: Blocking::WALL,
            levels: Vec::new(),
            style: None,
            thickness: None,
            opaque: Opaque::default(),
        });
        let doc = foundry(&s, &one(baked()), &images());
        let walls = doc["walls"].as_array().unwrap();
        let doors = walls.iter().filter(|w| w["door"] != 0).count();
        assert_eq!(doors, 1, "the secret door once");
        // The copy's pieces between the openings are the original's:
        // written once, so the walls stay wall, door, wall, window.
        assert_eq!(walls.len(), 4, "{walls:?}");
    }

    #[test]
    fn a_wall_drawn_twice_is_written_once() {
        let mut s = scene();
        s.doors.clear();
        let copy = Wall {
            id: WallId(2),
            ..s.walls[0].clone()
        };
        s.walls.push(copy);
        let doc = foundry(&s, &one(baked()), &images());
        assert_eq!(doc["walls"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn what_is_drawn_upstairs_becomes_a_surface_with_walls_at_its_edges() {
        use mapsloth_application::{
            document::{Document, new_scene},
            levels as levels_of,
            ports::SequentialIdGenerator,
        };
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        levels_of::add_level(doc.editor_mut(), &mut ids, "Roofs").unwrap();
        let scene = doc.scene().clone();
        // Upstairs a roof is drawn at cells (1, 1)–(3, 3) of a 10 × 8 map;
        // the rest is see-through.
        let (w, h) = (1000u32, 800u32);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for y in 100..300 {
            for x in 100..300 {
                rgba[((y * w + x) * 4 + 3) as usize] = 255;
            }
        }
        let roof = Baked {
            image: DecodedImage {
                width: w,
                height: h,
                rgba,
            },
            ..baked()
        };
        let infos = scene.levels();
        let levels = vec![
            LevelBake {
                info: infos[0].clone(),
                baked: baked(),
                foreground: None,
            },
            LevelBake {
                info: infos[1].clone(),
                baked: roof,
                foreground: None,
            },
        ];
        let doc = foundry(&scene, &levels, &named(&["a.png", "b.png"]));
        let surfaces: Vec<&Value> = doc["regions"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["behaviors"][0]["type"] == "defineSurface")
            .collect();
        assert_eq!(surfaces.len(), 1);
        let surface = surfaces[0];
        let (ground, upper) = (&levels[0].info, &levels[1].info);
        assert_eq!(
            surface["elevation"],
            json!({ "bottom": ground.elevation, "top": upper.elevation, "topInclusive": false })
        );
        assert_eq!(
            surface["levels"],
            json!([level_doc_id(ground.id), level_doc_id(upper.id)])
        );
        assert_eq!(surface["behaviors"][0]["system"]["placement"], "top");
        let points: Vec<f64> = surface["shapes"][0]["points"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect();
        let (lo, hi) = points
            .iter()
            .fold((f64::MAX, f64::MIN), |(a, b), &v| (a.min(v), b.max(v)));
        assert!(
            (lo - 100.0).abs() <= 15.0 && (hi - 300.0).abs() <= 15.0,
            "{lo}..{hi}"
        );
        // Its edges stop movement upstairs only; sight passes.
        let edges: Vec<&Value> = doc["walls"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|w| w["levels"] == json!([level_doc_id(upper.id)]))
            .collect();
        assert!(edges.len() >= 4, "{} edge walls", edges.len());
        assert!(edges.iter().all(|w| w["move"] == 20 && w["sight"] == 0));
    }

    #[test]
    fn foregrounds_are_written_next_to_their_level() {
        let root = std::env::temp_dir().join(format!("mapsloth-foundry-{}", std::process::id()));
        // An export folder, as the export dialog makes it.
        let dir = root.join("crypt");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("crypt.json");
        let small = || Baked {
            image: DecodedImage {
                width: 2,
                height: 2,
                rgba: vec![0; 16],
            },
            pixels_per_cell: 1,
            missing: Vec::new(),
        };
        let mut levels = one(small());
        levels[0].foreground = Some(small());
        FoundryExporter.export(&scene(), &levels, &path).unwrap();
        let doc: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        // Found once the folder is copied into Foundry's Data/mapsloth/.
        assert_eq!(
            doc["levels"][0]["foreground"]["src"],
            "mapsloth/crypt/crypt-foreground.png"
        );
        assert_eq!(
            doc["levels"][0]["background"]["src"],
            "mapsloth/crypt/crypt.png"
        );
        assert!(dir.join("crypt-foreground.png").exists());
        assert!(FoundryExporter.split_overhead());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn scene_settings_and_lights_use_foundry_units() {
        let doc = foundry(&scene(), &one(baked()), &images());
        assert_eq!(doc["grid"]["size"], 100);
        assert_eq!(doc["grid"]["distance"], 5.0);
        assert!(
            doc.get("background").is_none(),
            "no pre-levels background, which v14 would migrate into one empty level"
        );
        assert_eq!(doc["_stats"]["coreVersion"], FOUNDRY_CORE_VERSION);
        assert_eq!(doc["levels"][0]["background"]["src"], "crypt.png");
        let light = &doc["lights"][0];
        assert_eq!(
            (light["x"].clone(), light["y"].clone()),
            (json!(200.0), json!(200.0))
        );
        assert_eq!(light["config"]["dim"], 40.0, "8 cells × 5 ft");
        assert_eq!(light["config"]["color"], "#ffb060");
    }

    #[test]
    fn fluids_become_regions_with_holes_and_tags() {
        let mut s = scene();
        let square = |x: f64, y: f64, d: f64| {
            vec![
                Point::new(x, y),
                Point::new(x + d, y),
                Point::new(x + d, y + d),
                Point::new(x, y + d),
            ]
        };
        s.fluids.push(Fluid {
            id: FluidId(1),
            kind: FluidKind::Swamp,
            polygon: square(0.0, 0.0, 4.0),
            holes: vec![square(1.0, 1.0, 1.0)],
            depth: 0.5,
            flow: None,
            gameplay: FluidKind::Swamp.default_gameplay(),
            opaque: Opaque::default(),
        });
        let doc = foundry(&s, &one(baked()), &images());
        let region = &doc["regions"][0];
        assert_eq!(region["name"], "Swamp");
        assert_eq!(
            region["shapes"][0]["points"],
            json!([0.0, 0.0, 400.0, 0.0, 400.0, 400.0, 0.0, 400.0])
        );
        assert_eq!(region["shapes"][1]["hole"], true);
        assert_eq!(
            region["flags"]["mapsloth"]["gameplay"][0],
            "difficult-terrain"
        );
    }

    #[test]
    fn levels_become_foundry_levels_with_walls_and_lights_on_them() {
        let mut s = scene();
        let upper = LevelInfo {
            id: LevelId(0xab),
            name: "Upper floor".into(),
            elevation: 10.0,
            height: 10.0,
        };
        s.walls[0].levels = vec![upper.id];
        let levels = vec![
            LevelBake {
                info: LevelInfo::ground(),
                baked: baked(),
                foreground: None,
            },
            LevelBake {
                info: upper.clone(),
                baked: baked(),
                foreground: None,
            },
        ];
        let images = named(&["crypt-1.png", "crypt-2.png"]);
        let doc = foundry(&s, &levels, &images);
        let fl = doc["levels"].as_array().unwrap();
        assert_eq!(fl.len(), 2);
        assert_eq!(fl[1]["name"], "Upper floor");
        assert_eq!(fl[1]["elevation"], json!({ "bottom": 10.0, "top": 20.0 }));
        assert_eq!(fl[1]["background"]["src"], "crypt-2.png");
        assert!(fl[1]["foreground"]["src"].is_null(), "no overhead art");
        assert_eq!(
            fl[1]["visibility"]["levels"],
            json!(["0000000000000000"]),
            "the upper floor looks down onto the ground"
        );
        assert_eq!(
            fl[0]["visibility"]["levels"],
            json!([]),
            "the ground doesn't show what is above it (ADR-0052)"
        );
        assert_eq!(
            doc["initialLevel"], "0000000000000000",
            "opens on the ground"
        );
        assert_eq!(
            doc["walls"][0]["levels"],
            json!(["00000000000000ab"]),
            "upper floor only"
        );
        assert_eq!(
            doc["lights"][0]["levels"],
            json!(["0000000000000000", "00000000000000ab"]),
            "no level set: every level"
        );
    }

    #[test]
    fn darkness_sets_the_scene_environment_so_lights_show() {
        let mut s = scene();
        s.darkness = 0.7;
        let doc = foundry(&s, &one(baked()), &images());
        assert_eq!(doc["environment"]["darknessLevel"], 0.7);
        assert_eq!(doc["environment"]["globalLight"]["enabled"], false);
    }

    #[test]
    fn export_writes_the_json_and_the_background() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("crypt.json");
        let mut b = baked();
        b.image = DecodedImage {
            width: 2,
            height: 1,
            rgba: vec![0; 8],
        };
        FoundryExporter.export(&scene(), &one(b), &path).unwrap();
        assert!(dir.path().join("crypt.png").exists());
        let doc: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(doc["name"], "Crypt");
    }
    #[test]
    fn portals_become_change_level_and_teleport_regions() {
        let mut s = scene();
        let upper = LevelInfo {
            id: LevelId(0xab),
            name: "Upper floor".into(),
            elevation: 10.0,
            height: 10.0,
        };
        let area = |x: f64| Rect::spanning(Point::new(x, 1.0), Point::new(x + 1.0, 2.0));
        let anchor = |id: u128, x: f64, level: Option<LevelId>| Anchor {
            id: AnchorId(id),
            rect: area(x),
            facing: 0.0,
            level,
        };
        let portal = |id: u128, target: Target| Portal {
            id: PortalId(id),
            label: format!("P{id}"),
            anchor: anchor(id * 10, 1.0, None),
            target,
            bidirectional: true,
            trigger: Trigger::Enter,
            elevation_change: 0.0,
            active: true,
            levels: vec![LevelId(0)],
            opaque: Opaque::default(),
        };
        s.portals = vec![
            portal(1, Target::Here(anchor(11, 1.0, Some(upper.id)))),
            portal(2, Target::Here(anchor(21, 5.0, None))),
        ];
        let levels = vec![
            LevelBake {
                info: LevelInfo::ground(),
                baked: baked(),
                foreground: None,
            },
            LevelBake {
                info: upper,
                baked: baked(),
                foreground: None,
            },
        ];
        let doc = foundry(&s, &levels, &named(&["a.png", "b.png"]));
        let regions = doc["regions"].as_array().unwrap();
        let stairs = &regions[0];
        assert_eq!(stairs["behaviors"][0]["type"], "changeLevel");
        assert_eq!(
            stairs["levels"],
            json!(["0000000000000000", "00000000000000ab"])
        );
        assert_eq!(
            stairs["elevation"],
            json!({ "bottom": 0.0, "top": 20.0, "topInclusive": false }),
            "from the lower level's bottom to the upper one's top"
        );
        let (from, to) = (&regions[1], &regions[2]);
        let scene_id = doc["_id"].as_str().unwrap();
        assert_eq!(from["behaviors"][0]["type"], "teleportToken");
        assert_eq!(
            from["behaviors"][0]["system"]["destinations"][0],
            format!("Scene.{scene_id}.Region.{}", to["_id"].as_str().unwrap())
        );
        assert_eq!(
            to["behaviors"][0]["system"]["destinations"][0],
            format!("Scene.{scene_id}.Region.{}", from["_id"].as_str().unwrap()),
            "both ways"
        );
        assert_eq!(regions.len(), 3);
    }
}
