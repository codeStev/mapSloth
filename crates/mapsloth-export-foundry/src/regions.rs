//! Regions: liquids, the surfaces tokens stand on (ADR-0052) and portals
//! (ADR-0033).

use mapsloth_application::{
    bake::{LevelBake, drawn_shapes, level_view},
    levels,
};
use mapsloth_domain::{
    fluid::FluidKind,
    geometry::{Point, Rect},
    id::LevelId,
    level::LevelInfo,
    portal::{Portal, Target, Trigger},
    scene::Scene,
};
use serde_json::{Value, json};

use crate::scene::{Pixels, doc_id, level_doc_id};

/// Liquids are art: each level's own become regions on that level.
pub fn fluids(scene: &Scene, levels: &[LevelBake], px: Pixels) -> Vec<Value> {
    let views: Vec<(String, Scene)> = levels
        .iter()
        .filter_map(|l| Some((level_doc_id(l.info.id), level_view(scene, l.info.id)?)))
        .collect();
    views
        .iter()
        .flat_map(|(level, view)| {
            view.fluids
                .iter()
                .filter(|f| view.is_shown(f.layer))
                .map(move |f| (level, f))
        })
        .map(|(level, f)| {
            let ring = |r: &[Point], hole: bool| {
                let points: Vec<f64> = r
                    .iter()
                    .flat_map(|p| {
                        let q = px.at(*p);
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
        .collect()
}

/// What tokens stand on, per level that lies above another on its side of
/// the ground (ADR-0052): the drawn parts of its bake (floors, roofs, any
/// art) become a Define Surface region at the top of the band below, on
/// the level below and every level from this one up on that side; their
/// edges become walls blocking only movement on this level, so tokens
/// can't walk into the air.
pub fn surfaces(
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

/// What the region of `p` does.
fn behavior(p: &Portal, kind: &str, system: Value) -> Value {
    json!({ "name": p.label, "type": kind, "system": system,
            // Only the GM moves tokens: off until switched on.
            "disabled": !p.active || p.trigger == Trigger::Gm })
}

/// `p` moves tokens to region `to` of the scene with id `scene`.
pub fn teleport(p: &Portal, scene: &str, to: &str) -> Value {
    behavior(
        p,
        "teleportToken",
        json!({
            "destinations": [format!("Scene.{scene}.Region.{to}")],
            "choice": p.trigger == Trigger::Interact,
        }),
    )
}

/// Portals as regions (Foundry v14): stairs with both ends at the same spot
/// on two levels become one Change Level region on both; other same-map
/// links become Teleport Token regions pointing at each other; links to
/// other maps are regions whose flags name the target.
pub fn portals(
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
    let teleport = |p: &Portal, to: &str| teleport(p, scene_id, to);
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
