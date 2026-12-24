//! Driven adapter: Universal VTT exporter (`.dd2vtt`, format 0.3; ADR-0027).
//!
//! Walls that block sight become `line_of_sight` polylines, split where
//! doors and windows are (secret doors stay wall: the format has none);
//! doors become `portals`; lights that are on become `lights`;
//! the baked map is embedded in base64 (PNG, WebP or JPEG, ADR-0118). Coordinates are grid units.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Arc,
};

use mapsloth_application::{
    bake::{LevelBake, level_view},
    doors,
};
use mapsloth_domain::{
    door::{DoorKind, DoorState},
    geometry::Point,
    scene::Scene,
    wall::Block,
};
use mapsloth_image_encoding::encode;
use mapsloth_plugin_api::{ExportError, Exporter, ImageFormat, VttData, level_path, level_paths};
use serde_json::{Value, json};

/// Writes Universal VTT files (`.dd2vtt`).
#[derive(Debug, Default, Clone, Copy)]
pub struct UvttExporter {
    /// The embedded image's format.
    pub images: ImageFormat,
}

impl Exporter for UvttExporter {
    fn name(&self) -> &str {
        "Universal VTT"
    }

    fn extension(&self) -> &str {
        "dd2vtt"
    }

    fn with_images(&self, images: ImageFormat) -> Option<Arc<dyn Exporter>> {
        Some(Arc::new(Self { images }))
    }

    // The format has no portals between levels: one file per level.
    fn vtt_data(&self) -> VttData {
        VttData {
            walls: true,
            doors: true,
            lights: true,
            light_directions: false,
            stairs: false,
            // No tiles: tile layers stay in the image (ADR-0084).
            tiles: false,
        }
    }

    /// One file per level (Universal VTT has no levels), each with that
    /// level's walls, doors and lights.
    fn export(&self, scene: &Scene, levels: &[LevelBake], path: &Path) -> Result<(), ExportError> {
        for (i, level) in levels.iter().enumerate() {
            let view = level_view(scene, level.info.id)
                .ok_or_else(|| ExportError::Encode(format!("level {} is gone", level.info.name)))?;
            let image = encode(&level.baked.image, self.images)?;
            let document = uvtt(&view, level.baked.pixels_per_cell, &base64(&image));
            let text =
                serde_json::to_string(&document).map_err(|e| ExportError::Encode(e.to_string()))?;
            let file = level_path(path, levels, i);
            std::fs::write(&file, text)
                .map_err(|e| ExportError::Io(format!("{}: {e}", file.display())))?;
        }
        Ok(())
    }

    fn files(&self, scene: &Scene, path: &Path) -> Vec<PathBuf> {
        level_paths(path, scene)
    }
}

fn point(p: Point) -> Value {
    json!({ "x": p.x, "y": p.y })
}

/// The `.dd2vtt` document for `scene`, with `image` in base64.
pub fn uvtt(scene: &Scene, pixels_per_cell: u32, image: &str) -> Value {
    let mut lines: Vec<Vec<Point>> = Vec::new();
    for wall in scene
        .level_walls()
        .filter(|w| w.blocks.sight != Block::None)
    {
        // Walk the wall, starting a new polyline after every door gap.
        let mut current: Vec<Point> = vec![wall.points[0]];
        for (i, (a, b)) in wall.segments().enumerate() {
            // Also doors of walls lying on this one: a doubled wall must
            // not close an open door.
            let at = |t: f64| Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
            let mut done = 0.0;
            // Universal VTT has no secret doors: they stay wall, so players
            // don't find them (the GM can make them doors in the VTT).
            let open = doors::gaps(scene, wall, i)
                .into_iter()
                .filter(|g| g.door.kind != DoorKind::Secret);
            for gap in open {
                let (g0, g1) = gap.span;
                if g1 <= done {
                    continue;
                }
                current.push(at(g0.max(done)));
                lines.push(std::mem::take(&mut current));
                current = vec![at(g1)];
                done = g1;
            }
            current.push(b);
        }
        lines.push(current);
    }
    let line_of_sight: Vec<Value> = clean(lines)
        .into_iter()
        .map(|line| Value::Array(line.into_iter().map(point).collect()))
        .collect();
    let portals: Vec<Value> = scene
        .level_doors()
        // Windows let sight through; UVTT portals are doors, so windows are
        // only a gap in the line of sight. Secret doors stay wall.
        .filter(|d| !matches!(d.kind, DoorKind::Window | DoorKind::Secret))
        // A broken door is only a gap (ADR-0070).
        .filter(|d| d.state != DoorState::Broken)
        .filter_map(|d| {
            let (a, b) = d.endpoints(scene.wall(d.wall)?)?;
            Some(json!({
                "position": point(Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0)),
                "bounds": [point(a), point(b)],
                "rotation": (b.y - a.y).atan2(b.x - a.x),
                "closed": d.state != DoorState::Open,
                "freestanding": false,
            }))
        })
        .collect();
    let lights: Vec<Value> = scene
        .level_lights()
        .filter(|l| l.on)
        .map(|l| {
            json!({
                "position": point(l.position),
                "range": l.dim,
                "intensity": l.intensity,
                "color": format!("ff{:02x}{:02x}{:02x}", l.color.r, l.color.g, l.color.b),
                "shadows": true,
            })
        })
        .collect();
    json!({
        "format": 0.3,
        "resolution": {
            "map_origin": { "x": 0.0, "y": 0.0 },
            "map_size": { "x": scene.size.x, "y": scene.size.y },
            "pixels_per_grid": pixels_per_cell,
        },
        "line_of_sight": line_of_sight,
        "objects_line_of_sight": [],
        "portals": portals,
        // ARGB, as `.dd2vtt` files store it: darker maps get a darker gray.
        "environment": { "baked_lighting": false, "ambient_light": ambient_light(scene.darkness) },
        "lights": lights,
        "image": image,
    })
}

/// The ambient light color (`aarrggbb`) for a map's darkness.
/// Wall lines without repeated points, zero-length pieces or segments
/// written before (doubled walls), split where a segment was dropped.
fn clean(lines: Vec<Vec<Point>>) -> Vec<Vec<Point>> {
    // Segments by their ends in either order, at 1/1000 of a cell.
    let key = |a: Point, b: Point| {
        let k = |p: Point| ((p.x * 1000.0).round() as i64, (p.y * 1000.0).round() as i64);
        let (a, b) = (k(a), k(b));
        if a <= b { (a, b) } else { (b, a) }
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for line in lines {
        let mut current: Vec<Point> = Vec::new();
        for w in line.windows(2) {
            let (a, b) = (w[0], w[1]);
            if a.distance(b) <= 1e-6 {
                continue;
            }
            if seen.insert(key(a, b)) {
                if current.is_empty() {
                    current.push(a);
                }
                current.push(b);
            } else if current.len() >= 2 {
                out.push(std::mem::take(&mut current));
            } else {
                current.clear();
            }
        }
        if current.len() >= 2 {
            out.push(current);
        }
    }
    out
}

fn ambient_light(darkness: f64) -> String {
    let gray = ((1.0 - darkness.clamp(0.0, 1.0)) * 255.0).round() as u8;
    format!("ff{gray:02x}{gray:02x}{gray:02x}")
}

/// Standard base64 with padding.
pub fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use mapsloth_application::{bake::Baked, ports::DecodedImage, testing::assert_golden};
    use mapsloth_domain::{
        door::Door,
        id::{DoorId, LightId, SceneId, WallId},
        light::Light,
        opaque::Opaque,
        scene::Grid,
        wall::{Blocking, Wall},
    };

    use super::*;

    #[test]
    fn base64_matches_the_rfc_examples() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    fn scene() -> Scene {
        let mut s = Scene::new(
            SceneId(1),
            "t",
            Grid::default(),
            Point::new(10.0, 8.0),
            vec![],
        );
        s.walls.push(Wall {
            id: WallId(1),
            points: vec![
                Point::new(0.0, 0.0),
                Point::new(4.0, 0.0),
                Point::new(4.0, 4.0),
            ],
            blocks: Blocking::WALL,
            levels: Vec::new(),
            style: None,
            thickness: None,
            one_way: None,
            proximity: None,
            opaque: Opaque::default(),
        });
        s.walls.push(Wall {
            id: WallId(2),
            points: vec![Point::new(6.0, 0.0), Point::new(6.0, 4.0)],
            blocks: Blocking::INVISIBLE,
            levels: Vec::new(),
            style: None,
            thickness: None,
            one_way: None,
            proximity: None,
            opaque: Opaque::default(),
        });
        s.doors.push(Door {
            id: DoorId(1),
            wall: WallId(1),
            segment: 0,
            span: (0.25, 0.5),
            kind: DoorKind::Door,
            state: DoorState::Open,
            art: None,
            animation: Default::default(),
            sound: None,
            opaque: Opaque::default(),
        });
        s.lights
            .push(Light::torch(LightId(1), Point::new(2.0, 2.0)));
        let mut off = Light::torch(LightId(2), Point::new(8.0, 2.0));
        off.on = false;
        s.lights.push(off);
        s
    }

    /// The whole document, against `tests/golden/uvtt.dd2vtt`
    /// (docs/testing-strategy.md, "Export").
    #[test]
    fn the_document_matches_the_golden_file() {
        let doc = uvtt(&scene(), 100, "aW1hZ2U=");
        let text = serde_json::to_string_pretty(&doc).unwrap() + "\n";
        assert_golden(Path::new("tests/golden/uvtt.dd2vtt"), &text);
    }

    #[test]
    fn darkness_becomes_a_darker_ambient_light() {
        let mut s = scene();
        assert_eq!(
            uvtt(&s, 100, "")["environment"]["ambient_light"],
            "ffffffff"
        );
        s.darkness = 1.0;
        assert_eq!(
            uvtt(&s, 100, "")["environment"]["ambient_light"],
            "ff000000"
        );
    }

    #[test]
    fn walls_split_at_doors_which_become_portals() {
        let doc = uvtt(&scene(), 100, "");
        let los = doc["line_of_sight"].as_array().unwrap();
        assert_eq!(
            los.len(),
            2,
            "split at the door; the invisible wall isn't sight-blocking"
        );
        assert_eq!(
            los[0],
            json!([{ "x": 0.0, "y": 0.0 }, { "x": 1.0, "y": 0.0 }])
        );
        assert_eq!(los[1][0], json!({ "x": 2.0, "y": 0.0 }));
        assert_eq!(
            los[1].as_array().unwrap().len(),
            3,
            "continues around the corner"
        );
        let portal = &doc["portals"][0];
        assert_eq!(portal["position"], json!({ "x": 1.5, "y": 0.0 }));
        assert_eq!(portal["closed"], false);
        assert_eq!(
            doc["lights"].as_array().unwrap().len(),
            1,
            "only lights that are on"
        );
        assert_eq!(doc["lights"][0]["color"], "ffffb060");
        assert_eq!(doc["resolution"]["pixels_per_grid"], 100);
    }

    #[test]
    fn doors_open_walls_lying_on_their_own() {
        let mut s = scene();
        // The next room's copy of the shared wall, drawn the other way round.
        s.walls.push(Wall {
            id: WallId(3),
            points: vec![Point::new(4.0, 0.0), Point::new(0.0, 0.0)],
            blocks: Blocking::WALL,
            levels: Vec::new(),
            style: None,
            thickness: None,
            one_way: None,
            proximity: None,
            opaque: Opaque::default(),
        });
        let doc = uvtt(&s, 100, "");
        let los = doc["line_of_sight"].as_array().unwrap();
        let through_door = los.iter().any(|line| {
            line.as_array().unwrap().windows(2).any(|w| {
                let (a, b) = (w[0]["x"].as_f64().unwrap(), w[1]["x"].as_f64().unwrap());
                w[0]["y"] == 0.0 && w[1]["y"] == 0.0 && a.min(b) < 1.5 && a.max(b) > 1.5
            })
        });
        assert!(!through_door, "{los:?}");
        assert_eq!(doc["portals"].as_array().unwrap().len(), 1, "one door");
    }

    #[test]
    fn wall_lines_have_no_zero_length_or_doubled_segments() {
        let a = Point::new(0.0, 0.0);
        let b = Point::new(4.0, 0.0);
        let c = Point::new(4.0, 4.0);
        let lines = vec![
            // A door at the very start leaves a point on its own.
            vec![a, a],
            vec![a, b, b, c],
            // The other room's copy of a b, then a new piece.
            vec![b, a, Point::new(0.0, 4.0)],
        ];
        assert_eq!(clean(lines), [vec![a, b, c], vec![a, Point::new(0.0, 4.0)]]);
    }

    #[test]
    fn secret_doors_stay_wall() {
        let mut s = scene();
        s.doors[0].kind = DoorKind::Secret;
        let doc = uvtt(&s, 100, "");
        assert!(
            doc["portals"].as_array().unwrap().is_empty(),
            "not shown as a door"
        );
        assert_eq!(
            doc["line_of_sight"][0][1],
            json!({ "x": 4.0, "y": 0.0 }),
            "no gap where it is"
        );
    }

    #[test]
    fn a_broken_door_is_only_a_gap() {
        let mut s = scene();
        s.doors[0].state = DoorState::Broken;
        let doc = uvtt(&s, 100, "");
        assert!(doc["portals"].as_array().unwrap().is_empty(), "no door");
        assert_ne!(
            doc["line_of_sight"][0][1],
            json!({ "x": 4.0, "y": 0.0 }),
            "a gap where it is"
        );
    }

    #[test]
    fn export_writes_json_with_the_embedded_png() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("map.dd2vtt");
        let baked = Baked {
            image: DecodedImage {
                width: 1,
                height: 1,
                rgba: vec![1, 2, 3, 255],
            },
            pixels_per_cell: 50,
            missing: Vec::new(),
        };
        let s = scene();
        let level = LevelBake {
            info: s.level.clone(),
            baked,
            foreground: None,
        };
        UvttExporter::default()
            .export(&s, std::slice::from_ref(&level), &path)
            .unwrap();
        let doc: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let image = doc["image"].as_str().unwrap();
        assert!(
            image.starts_with("iVBORw0KGgo"),
            "base64 of the PNG signature"
        );
        assert_eq!(doc["format"], 0.3);
        let webp = UvttExporter::default()
            .with_images(ImageFormat::WebP)
            .unwrap();
        webp.export(&s, &[level], &path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains(r#""image":"UklGR"#), "base64 of RIFF");
    }
}
