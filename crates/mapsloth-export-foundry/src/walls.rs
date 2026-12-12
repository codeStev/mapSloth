//! Walls as Foundry wall documents: one per segment piece, door spans as
//! door walls, shared walls written once.

use std::collections::{HashMap, HashSet};

use mapsloth_application::{art, bake::animated, doors};
use mapsloth_domain::{
    door::{Door, DoorKind, DoorState, OpenStyle},
    geometry::Point,
    scene::ContentHash,
    scene::Scene,
    wall::{Block, Blocking, OneWay, Proximity, ProximityMode},
};
use serde_json::{Value, json};

use crate::scene::{Pixels, Placement};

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
pub fn wall(a: Point, b: Point, blocks: Blocking, door: Option<&Door>) -> Value {
    let (mut blocks, mut door_type, mut door_state) = (blocks, 0, 0);
    if let Some(d) = door {
        match d.kind {
            // A window blocks movement but lets sight and light through.
            DoorKind::Window => {
                blocks = Blocking {
                    movement: Block::Full,
                    sight: Block::None,
                    light: Block::None,
                    // A broken window lets sound through, too (ADR-0070).
                    sound: if d.state == DoorState::Broken {
                        Block::None
                    } else {
                        Block::Limited
                    },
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
                // Not written: a broken door is a gap (ADR-0070).
                DoorState::Broken => 1,
            };
        }
    }
    let mut doc = json!({
        "c": [a.x.round(), a.y.round(), b.x.round(), b.y.round()],
        "move": movement(blocks.movement),
        "sight": sense(blocks.sight),
        "light": sense(blocks.light),
        "sound": sense(blocks.sound),
        "door": door_type,
        "ds": door_state,
        "dir": 0,
    });
    // The sound Foundry plays opening and closing it (ADR-0081).
    if let Some(sound) = door.filter(|_| door_type != 0).and_then(|d| d.sound) {
        doc["doorSound"] = json!(sound.key());
    }
    doc
}

/// A one-way and proximity wall's senses in Foundry (ADR-0083): `dir`
/// from `side`, a point on the side the wall blocks from (pixels), so the
/// piece's end order doesn't matter. Foundry ignores a one-way wall for a
/// source on the side `Edge#orientPoint` names `dir` (`orient2dFast` < 0:
/// 1, else 2; `ClockwiseSweepPolygon`, `Wall#canRayIntersect`), so `dir`
/// is the side opposite `side`. Sight and light that it blocks become
/// proximity (30: passed up close) or distance (40: passed from afar)
/// with `threshold` in scene units (`units` per cell).
fn senses(doc: &mut Value, side: Option<Point>, proximity: Option<Proximity>, units: f64) {
    if let Some(p) = side {
        let c: Vec<f64> = (0..4)
            .map(|i| doc["c"][i].as_f64().unwrap_or(0.0))
            .collect();
        // Foundry's orient2dFast(a, b, p).
        let orient = (c[1] - p.y) * (c[2] - p.x) - (c[0] - p.x) * (c[3] - p.y);
        doc["dir"] = json!(if orient < 0.0 { 2 } else { 1 });
    }
    let Some(p) = proximity else {
        return;
    };
    let kind = match p.mode {
        ProximityMode::Near => 30,
        ProximityMode::Far => 40,
    };
    let distance = p.distance * units;
    for sense in ["sight", "light"] {
        if doc[sense].as_u64().is_some_and(|s| s > 0) {
            doc[sense] = json!(kind);
            doc["threshold"][sense] = json!(distance);
        }
    }
}

/// Door images Foundry draws itself: the image's path in Foundry's user
/// data and its pixels per grid cell, by asset (ADR-0066).
pub type DoorTextures = HashMap<ContentHash, (String, f64)>;

/// Makes door wall `doc` an animated door with `door`'s image, if Foundry
/// draws it (a door, not a window, with an image written for it).
fn animate(doc: &mut Value, door: &Door, textures: &DoorTextures) {
    if doc["door"] == 0 || !animated(door) {
        return;
    }
    let Some((src, pixels_per_cell)) = door.art.as_ref().and_then(|a| textures.get(a)) else {
        return;
    };
    let style = match door.animation.style {
        OpenStyle::Swing => "swing",
        OpenStyle::Slide => "slide",
        OpenStyle::Ascend => "ascend",
        OpenStyle::Descend => "descend",
        OpenStyle::Swivel => "swivel",
    };
    // Foundry hinges a door at its wall's first end and swings it by
    // `direction` (ADR-0069).
    let c = |i: usize| doc["c"][i].as_f64().unwrap_or(0.0);
    let (a, b, direction) = art::foundry_opening(
        &door.animation,
        Point::new(c(0), c(1)),
        Point::new(c(2), c(3)),
    );
    doc["c"] = json!([a.x, a.y, b.x, b.y]);
    doc["animation"] = json!({
        "type": style,
        "texture": src,
        "double": door.animation.double,
        "direction": direction as i64,
    });
    // Foundry scales the image's height by grid size / this: as tall as
    // MapSloth draws it.
    doc["flags"] = json!({ "core": { "textureGridSize": pixels_per_cell.round() } });
}

/// A plain wall's ends in whole pixels, the lower end first.
type Ends = (i64, i64, i64, i64);

/// Collects wall documents. A plain wall already written (same ends, same
/// levels) isn't written again: the other room's copy of a shared wall.
#[derive(Default)]
pub struct Walls {
    docs: Vec<Value>,
    written: HashSet<(Ends, Vec<String>)>,
}

impl Walls {
    /// Adds wall document `doc` on `levels`; zero-length and repeated plain
    /// walls are dropped.
    pub fn push(&mut self, mut doc: Value, levels: &[String]) {
        if doc["door"] == 0 {
            let c: Vec<i64> = (0..4)
                .map(|i| doc["c"][i].as_f64().unwrap_or(0.0) as i64)
                .collect();
            let ends = if (c[0], c[1]) <= (c[2], c[3]) {
                (c[0], c[1], c[2], c[3])
            } else {
                (c[2], c[3], c[0], c[1])
            };
            if c[0..2] == c[2..4] || !self.written.insert((ends, levels.to_vec())) {
                return;
            }
        }
        doc["levels"] = json!(levels);
        self.docs.push(doc);
    }

    /// Every wall of `scene`, split at its doors. Doors of walls lying on
    /// a wall only leave a gap in it: their own wall carries the door.
    pub fn push_scene(
        &mut self,
        scene: &Scene,
        px: Pixels,
        on: &Placement,
        textures: &DoorTextures,
    ) {
        let units = scene.grid.cell_size;
        for w in &scene.walls {
            let wall_levels = on.levels(&w.levels);
            for (i, (a, b)) in w.segments().enumerate() {
                let at = |t: f64| px.at(Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t));
                // A point on the side a one-way wall blocks from (pixels).
                let side = w.one_way.map(|s| {
                    let (dx, dy) = (b.x - a.x, b.y - a.y);
                    let len = dx.hypot(dy).max(1e-9);
                    let (nx, ny) = match s {
                        OneWay::Left => (dy / len, -dx / len),
                        OneWay::Right => (-dy / len, dx / len),
                    };
                    let mid = Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
                    px.at(Point::new(mid.x + nx * 0.5, mid.y + ny * 0.5))
                });
                let sensed = |mut doc: Value| {
                    senses(&mut doc, side, w.proximity, units);
                    doc
                };
                let mut start = 0.0;
                for gap in doors::gaps(scene, w, i) {
                    let (g0, g1) = gap.span;
                    if g1 <= start {
                        continue;
                    }
                    if g0 > start {
                        self.push(
                            sensed(wall(at(start), at(g0), w.blocks, None)),
                            &wall_levels,
                        );
                    }
                    // A broken door is a gap: no wall at all (ADR-0070).
                    let gone =
                        gap.door.state == DoorState::Broken && gap.door.kind != DoorKind::Window;
                    if gap.own && !gone {
                        let from = g0.max(start);
                        let mut doc = wall(at(from), at(g1), w.blocks, Some(gap.door));
                        animate(&mut doc, gap.door, textures);
                        self.push(sensed(doc), &wall_levels);
                    }
                    start = g1;
                }
                if start < 1.0 {
                    self.push(
                        sensed(wall(at(start), at(1.0), w.blocks, None)),
                        &wall_levels,
                    );
                }
            }
        }
    }

    /// The documents, in the order they were added.
    pub fn into_docs(self) -> Vec<Value> {
        self.docs
    }
}
