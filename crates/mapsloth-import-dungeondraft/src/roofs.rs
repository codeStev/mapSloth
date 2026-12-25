//! Roofs (ADR-0124): a ridge line with a width per side and a set of
//! textures. Each side of each ridge segment becomes a fill on the Roofs
//! layer with its tiles turned along the ridge; the ridge and the outline
//! get strips as paths. With Dungeondraft's shading on, the sides turned
//! from the sun are darker.

use mapsloth_application::ports::{ASSET_PIXELS_PER_CELL, IdGenerator};
use mapsloth_domain::{
    fill::Fill,
    geometry::Point,
    id::{FillId, LayerId, PathId},
    opaque::Opaque,
    path::Path,
    scene::{ContentHash, Scene},
};
use serde_json::Value;

use crate::{Assets, cells, godot::points, node_transform};

/// How dark a side straight away from the sun gets at full contrast.
const DARKEST: f64 = 0.8;
/// How much of a strip's width is soft: hardly any.
const STRIP_FADE: f64 = 0.01;

/// The sun of a level's roofs.
struct Sun {
    /// Sides falling this way are lit fully (a unit vector).
    lit: Point,
    /// 0 (no shading) to 1.
    contrast: f64,
}

impl Sun {
    fn of(settings: &Value) -> Self {
        let number = |key: &str, default: f64| {
            settings
                .get(key)
                .and_then(|v| {
                    v.as_f64()
                        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
                })
                .unwrap_or(default)
        };
        let shade = settings.get("shade").and_then(Value::as_bool);
        let angle = number("sun_direction", 45.0).to_radians();
        Self {
            lit: Point::new(angle.cos(), angle.sin()),
            contrast: if shade.unwrap_or(true) {
                number("shade_contrast", 0.5).clamp(0.0, 1.0)
            } else {
                0.0
            },
        }
    }

    /// How dark a side falling towards `normal` is.
    fn shade(&self, normal: Point) -> f64 {
        let facing = normal.x * self.lit.x + normal.y * self.lit.y;
        let shade = self.contrast * DARKEST * (1.0 - facing) / 2.0;
        if shade > 0.005 { shade } else { 0.0 }
    }
}

/// Dungeondraft's roof type with sloping ends (0: gable, 2: dormer).
const HIP: u64 = 1;

/// The level's roofs.
fn all(level: &Value) -> impl Iterator<Item = &Value> {
    level
        .get("roofs")
        .and_then(|settings| settings.get("roofs"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

/// How many of the level's roofs have sloping ends (drawn straight).
pub(crate) fn hip_roofs(level: &Value) -> usize {
    all(level)
        .filter(|r| r.get("type").and_then(Value::as_u64) == Some(HIP))
        .count()
}

/// Adds the level's roofs to `layer`.
pub(crate) fn roofs(
    scene: &mut Scene,
    level: &Value,
    ids: &mut dyn IdGenerator,
    assets: &mut Assets,
    layer: LayerId,
) {
    let Some(settings) = level.get("roofs") else {
        return;
    };
    let sun = Sun::of(settings);
    for roof in all(level) {
        let Some(tiles) = roof.get("texture").and_then(Value::as_str) else {
            continue;
        };
        let Some(texture) = assets.find(tiles) else {
            continue;
        };
        let place = node_transform(roof);
        let mut ridge: Vec<Point> = roof
            .get("points")
            .and_then(Value::as_str)
            .map(points)
            .unwrap_or_default()
            .into_iter()
            .map(|p| cells(place(p)))
            .collect();
        ridge.dedup_by(|a, b| a.distance(*b) < 1e-6);
        let half =
            roof.get("width").and_then(Value::as_f64).unwrap_or(256.0) / ASSET_PIXELS_PER_CELL;
        if ridge.len() < 2 || half <= 0.0 {
            continue;
        }
        let eaves = [offset(&ridge, half), offset(&ridge, -half)];
        for (eave, side) in eaves.iter().zip([1.0, -1.0]) {
            for (r, e) in ridge.windows(2).zip(eave.windows(2)) {
                let normal = normal(r[0], r[1]);
                let normal = Point::new(normal.x * side, normal.y * side);
                scene.fills.push(Fill {
                    id: FillId(ids.next_id()),
                    layer,
                    polygon: vec![r[0], r[1], e[1], e[0]],
                    texture: texture.clone(),
                    scale: 1.0,
                    // The tiles' top is at the ridge.
                    rotation: (-normal.x).atan2(normal.y).to_degrees().rem_euclid(360.0),
                    shade: sun.shade(normal),
                    tint: None,
                    opaque: Opaque::default(),
                });
            }
        }
        let [left, right] = eaves;
        let outline: Vec<Point> = left.into_iter().chain(right.into_iter().rev()).collect();
        // The outline first: the ridge lies over its ends.
        for (name, points, closed) in [("edge", outline, true), ("ridge", ridge, false)] {
            let Some(texture) = beside(tiles, name).and_then(|t| assets.find_optional(&t)) else {
                continue;
            };
            let strip = strip(PathId(ids.next_id()), layer, points, texture, assets);
            scene.paths.push(Path { closed, ..strip });
        }
    }
}

/// A straight-cornered path as wide as its texture is high.
fn strip(
    id: PathId,
    layer: LayerId,
    points: Vec<Point>,
    texture: ContentHash,
    assets: &Assets,
) -> Path {
    Path {
        id,
        layer: Some(layer),
        points,
        width: assets.size(&texture).y,
        texture,
        closed: false,
        smooth: false,
        fade: STRIP_FADE,
        opaque: Opaque::default(),
    }
}

/// The roof texture called `name` in the folder of `tiles`
/// (`…/Slate/tiles.png` → `…/Slate/ridge.png`).
fn beside(tiles: &str, name: &str) -> Option<String> {
    let (folder, file) = tiles.rsplit_once('/')?;
    let (_, extension) = file.rsplit_once('.')?;
    Some(format!("{folder}/{name}.{extension}"))
}

/// The unit vector across `a` → `b`, a quarter turn clockwise.
fn normal(a: Point, b: Point) -> Point {
    let l = b.distance(a).max(1e-9);
    Point::new(-(b.y - a.y) / l, (b.x - a.x) / l)
}

/// `line` moved sideways by `by` (along [`normal`] when positive),
/// with mitred corners.
fn offset(line: &[Point], by: f64) -> Vec<Point> {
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
