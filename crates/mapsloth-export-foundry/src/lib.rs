//! Driven adapter: Foundry VTT exporter (ADR-0027).
//!
//! Writes scene data for Foundry's "Import Data" (`<name>.json`) and the
//! baked background next to it (`<name>.png`). Walls become wall documents
//! per segment (door spans become door walls), lights become ambient
//! lights. Coordinates are pixels; light radii are in the grid's units.

use std::path::Path;

use image::{ImageFormat, RgbaImage};
use mapsloth_application::bake::Baked;
use mapsloth_domain::{
    door::{Door, DoorKind, DoorState},
    fluid::FluidKind,
    geometry::Point,
    scene::{DistanceUnit, GridKind, Scene},
    wall::{Block, Blocking},
};
use mapsloth_plugin_api::{ExportError, Exporter};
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

    fn export(&self, scene: &Scene, baked: &Baked, path: &Path) -> Result<(), ExportError> {
        let image_path = path.with_extension("png");
        let image_name = image_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "map.png".into());
        RgbaImage::from_raw(
            baked.image.width,
            baked.image.height,
            baked.image.rgba.clone(),
        )
        .ok_or_else(|| ExportError::Encode("image size doesn't match its pixels".into()))?
        .save_with_format(&image_path, ImageFormat::Png)
        .map_err(|e| ExportError::Io(format!("{}: {e}", image_path.display())))?;
        let document = foundry(scene, baked, &image_name);
        let text = serde_json::to_string_pretty(&document)
            .map_err(|e| ExportError::Encode(e.to_string()))?;
        std::fs::write(path, text).map_err(|e| ExportError::Io(format!("{}: {e}", path.display())))
    }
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

/// The scene data for `scene` with `background` (file name of the image).
pub fn foundry(scene: &Scene, baked: &Baked, background: &str) -> Value {
    let ppc = baked.pixels_per_cell as f64;
    let px = |p: Point| Point::new(p.x * ppc, p.y * ppc);
    let mut walls: Vec<Value> = Vec::new();
    for w in scene.level_walls() {
        for (i, (a, b)) in w.segments().enumerate() {
            let mut doors: Vec<&Door> = scene
                .doors
                .iter()
                .filter(|d| d.wall == w.id && d.segment == i)
                .collect();
            doors.sort_by(|x, y| x.span.0.total_cmp(&y.span.0));
            let at = |t: f64| px(Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t));
            let mut start = 0.0;
            for d in doors {
                if d.span.0 > start {
                    walls.push(wall(at(start), at(d.span.0), w.blocks, None));
                }
                walls.push(wall(at(d.span.0), at(d.span.1), w.blocks, Some(d)));
                start = d.span.1;
            }
            if start < 1.0 {
                walls.push(wall(at(start), at(1.0), w.blocks, None));
            }
        }
    }
    let distance = scene.grid.cell_size;
    let lights: Vec<Value> = scene
        .level_lights()
        .map(|l| {
            let p = px(l.position);
            json!({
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
    let regions: Vec<Value> = scene
        .fluids
        .iter()
        .map(|f| {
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
                "flags": { "mapsloth": {
                    "gameplay": f.gameplay,
                    "depth": f.depth,
                    "flow": f.flow.map(|fl| json!({
                        "dir": [fl.direction.x, fl.direction.y],
                        "speed": fl.speed,
                    })),
                } },
            })
        })
        .collect();
    json!({
        "name": scene.name,
        "width": baked.image.width,
        "height": baked.image.height,
        "padding": 0,
        "background": { "src": background },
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
        "tokenVision": true,
        "walls": walls,
        "lights": lights,
        "regions": regions,
    })
}

#[cfg(test)]
mod tests {
    use mapsloth_application::ports::DecodedImage;
    use mapsloth_domain::{
        fluid::Fluid,
        id::{DoorId, FluidId, LightId, SceneId, WallId},
        light::Light,
        opaque::Opaque,
        scene::Grid,
        wall::Wall,
    };

    use super::*;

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

    #[test]
    fn walls_are_split_into_door_and_window_pieces() {
        let doc = foundry(&scene(), &baked(), "crypt.png");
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
    fn scene_settings_and_lights_use_foundry_units() {
        let doc = foundry(&scene(), &baked(), "crypt.png");
        assert_eq!(doc["grid"]["size"], 100);
        assert_eq!(doc["grid"]["distance"], 5.0);
        assert_eq!(doc["background"]["src"], "crypt.png");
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
        let doc = foundry(&s, &baked(), "crypt.png");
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
    fn export_writes_the_json_and_the_background() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("crypt.json");
        let mut b = baked();
        b.image = DecodedImage {
            width: 2,
            height: 1,
            rgba: vec![0; 8],
        };
        FoundryExporter.export(&scene(), &b, &path).unwrap();
        assert!(dir.path().join("crypt.png").exists());
        let doc: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(doc["name"], "Crypt");
    }
}
