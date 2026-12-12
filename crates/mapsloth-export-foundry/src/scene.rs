//! The scene document: levels, grid, walls, lights and regions together.

use mapsloth_application::{
    bake::{Baked, LevelBake},
    levels,
};
use mapsloth_domain::{
    geometry::Point,
    id::LevelId,
    level::LevelInfo,
    scene::{DistanceUnit, GridKind, Scene},
    wall::Blocking,
};
use serde_json::{Value, json};

use crate::{
    LevelImages, regions,
    walls::{DoorTextures, Walls, wall},
};

/// The Foundry core version the scene data is written for (Scene Levels,
/// as in Foundry's own v14 demo scene).
pub const FOUNDRY_CORE_VERSION: &str = "14.362";

/// Grid units to the bake's pixels.
#[derive(Debug, Clone, Copy)]
pub struct Pixels(pub f64);

impl Pixels {
    /// `p` in pixels.
    pub fn at(self, p: Point) -> Point {
        Point::new(p.x * self.0, p.y * self.0)
    }
}

/// Which Foundry levels an element is on.
pub struct Placement {
    all: Vec<String>,
}

impl Placement {
    /// The Foundry level ids of `set`; an empty set means every level.
    pub fn levels(&self, set: &[LevelId]) -> Vec<String> {
        if set.is_empty() {
            self.all.clone()
        } else {
            set.iter().map(|id| level_doc_id(*id)).collect()
        }
    }
}

/// The scene data for `scene`: one Foundry level per baked level (`images`
/// are their file paths), walls, lights and regions with their levels.
pub fn foundry(
    scene: &Scene,
    levels: &[LevelBake],
    images: &[LevelImages],
    doors: &DoorTextures,
) -> Value {
    let Some(first) = levels.first() else {
        return Value::Null;
    };
    let baked = &first.baked;
    let px = Pixels(baked.pixels_per_cell as f64);
    let on = Placement {
        all: levels.iter().map(|l| level_doc_id(l.info.id)).collect(),
    };
    let mut walls = Walls::default();
    walls.push_scene(scene, px, &on, doors);
    let mut regions = regions::fluids(scene, levels, px);
    let (floors, edges) = regions::surfaces(levels, scene.size, |p| px.at(p));
    regions.extend(floors);
    // Edges of what tokens stand on block only movement, on that level.
    for (a, b, level) in edges {
        walls.push(
            wall(px.at(a), px.at(b), Blocking::INVISIBLE, None),
            &[level],
        );
    }
    let scene_id = doc_id(scene.id.0);
    regions.extend(regions::portals(
        scene,
        levels,
        &scene_id,
        |p| px.at(p),
        |set| on.levels(set),
    ));
    json!({
        "name": scene.name,
        "width": baked.image.width,
        "height": baked.image.height,
        "padding": 0,
        // Each level has its own images (like Foundry's demo). No scene
        // `background` key: v14 takes one as a pre-levels scene and migrates
        // it into a single empty level, dropping ours.
        "levels": level_docs(levels, images),
        "initialLevel": initial_level(levels).map(|l| level_doc_id(l.info.id)),
        "grid": grid(scene, baked),
        "_id": scene_id,
        "tokenVision": true,
        // Lights only show where the scene is dark (0 = midday, 1 = midnight).
        "environment": {
            "darknessLevel": scene.darkness,
            "globalLight": { "enabled": false },
        },
        "walls": walls.into_docs(),
        "lights": lights(scene, px, &on),
        "regions": regions,
        // Marks the data as v14, so importing it runs no migration from
        // older versions (which would rebuild the levels).
        "_stats": { "coreVersion": FOUNDRY_CORE_VERSION },
    })
}

/// One Foundry level per baked level, with its images and what it sees.
/// Foundry orders levels by `sort` (its level list, stepping up and down),
/// so they are numbered by elevation, not by the map's list order: a
/// level's *Floor at* may have been changed after it was added.
fn level_docs(levels: &[LevelBake], images: &[LevelImages]) -> Vec<Value> {
    let mut order: Vec<usize> = (0..levels.len()).collect();
    order.sort_by(|a, b| {
        levels[*a]
            .info
            .elevation
            .total_cmp(&levels[*b].info.elevation)
            .then(a.cmp(b))
    });
    let mut sort = vec![0; levels.len()];
    for (rank, i) in order.into_iter().enumerate() {
        sort[i] = rank;
    }
    levels
        .iter()
        .zip(images)
        .zip(sort)
        .map(|((l, image), i)| {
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
        .collect()
}

/// The grid: Foundry's type, the bake's cell size, the map's distance unit.
fn grid(scene: &Scene, baked: &Baked) -> Value {
    json!({
        // Foundry: gridless 0, square 1, odd-r rows 2, odd-q columns 4.
        "type": match scene.grid.kind {
            GridKind::None => 0,
            GridKind::Square => 1,
            GridKind::HexRow => 2,
            GridKind::HexColumn => 4,
        },
        "size": baked.pixels_per_cell,
        "distance": scene.grid.cell_size,
        "units": match &scene.grid.unit {
            DistanceUnit::Feet => "ft".to_string(),
            DistanceUnit::Meters => "m".to_string(),
            DistanceUnit::Other(u) => u.clone(),
        },
    })
}

/// Lights as ambient lights; radii in the grid's distance unit.
fn lights(scene: &Scene, px: Pixels, on: &Placement) -> Vec<Value> {
    let distance = scene.grid.cell_size;
    scene
        .lights
        .iter()
        .map(|l| {
            let p = px.at(l.position);
            // How it moves (ADR-0082); none: Foundry's steady light.
            let animation = l.animation.map_or_else(
                || json!({ "type": null }),
                |a| json!({ "type": a.kind.key(), "speed": a.speed, "intensity": a.intensity }),
            );
            json!({
                "levels": on.levels(&l.levels),
                "x": p.x.round(),
                "y": p.y.round(),
                "hidden": !l.on,
                // Foundry turns lights like MapSloth: clockwise from straight down.
                "rotation": l.rotation,
                "config": {
                    "angle": l.angle,
                    "bright": l.bright * distance,
                    "dim": l.dim * distance,
                    "color": format!("#{:02x}{:02x}{:02x}", l.color.r, l.color.g, l.color.b),
                    "alpha": (l.intensity * 0.5).clamp(0.0, 1.0),
                    "animation": animation,
                },
            })
        })
        .collect()
}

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
pub(crate) fn initial_level(levels: &[LevelBake]) -> Option<&LevelBake> {
    levels
        .iter()
        .filter(|l| l.info.elevation >= 0.0)
        .min_by(|a, b| a.info.elevation.total_cmp(&b.info.elevation))
        .or_else(|| levels.first())
}

/// Foundry document id (16 alphanumerics) of a level.
pub fn level_doc_id(id: LevelId) -> String {
    format!("{:016x}", id.0 as u64)
}

/// Foundry document id (16 hex digits) of a MapSloth id.
pub fn doc_id(id: u128) -> String {
    format!("{:016x}", id as u64)
}
