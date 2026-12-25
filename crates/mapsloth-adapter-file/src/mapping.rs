//! Mapping between `sloth-format` DTOs and the domain (ADR-0005). Fields the
//! domain doesn't model travel as `Opaque` JSON and are written back as-is.

use mapsloth_domain::{
    color::{Appearance, Color},
    command::MAX_MAP_CELLS,
    door::{Door, DoorAnimation, DoorKind, DoorSound, DoorState, Hinge, OpenStyle, SwingSide},
    fill::Fill,
    fluid::{Flow, Fluid, FluidKind},
    geometry::{Point, Rect, Transform},
    id::{
        AnchorId, DoorId, FillId, FluidId, LayerId, LevelId, LightId, NoteId, ObjectId, PaintId,
        PathId, PortalId, SceneId, WallId,
    },
    level::{Level, LevelInfo},
    light::{FULL_CIRCLE, Light, LightAnimation, LightAnimationKind},
    note::Note,
    opaque::Opaque,
    path::Path,
    portal::{Anchor, Portal, Target, Trigger},
    scene::{ContentHash, DistanceUnit, Grid, GridKind, Layer, LayerKind, PlacedObject, Scene},
    terrain::{MAX_SLOTS, Paint, Terrain},
    wall::{Block, Blocking, OneWay, Proximity, ProximityMode, Wall},
};
use serde_json::{Map, Value, json};
use sloth_format::{
    BlocksDto, BoundsDto, DoorDto, FillDto, FlowDto, FluidDto, GridDto, LayerDto, LevelDto,
    LightDto, MapDocument, NoteDto, ObjectDto, PaintDto, PathDto, PortalDto, PortalEndDto,
    SCHEMA_VERSION, TerrainDto, WallDto, base64,
};
use uuid::Uuid;

type Result<T> = std::result::Result<T, String>;

pub(crate) fn id(text: &str, what: &str) -> Result<u128> {
    Uuid::parse_str(text)
        .map(|u| u.as_u128())
        .map_err(|e| format!("invalid {what} id {text:?}: {e}"))
}

pub(crate) fn uuid(id: u128) -> String {
    Uuid::from_u128(id).hyphenated().to_string()
}

pub(crate) fn opaque(extra: Map<String, Value>) -> Opaque {
    if extra.is_empty() {
        Opaque::default()
    } else {
        Opaque::new(Value::Object(extra).to_string())
    }
}

/// `opaque` of `extra`, naming the values left in it for modelled fields
/// (`(field, value)`) that the domain didn't know (ADR-0089).
fn opaque_with_unknown(extra: Map<String, Value>, unknown: &[(&str, Option<String>)]) -> Opaque {
    unknown
        .iter()
        .filter_map(|(field, value)| Some((*field, value.clone()?)))
        .fold(opaque(extra), |o, (field, value)| {
            o.with_unknown(field, value)
        })
}

/// How a value the domain didn't know is named to the user: a text as it
/// is, anything else as JSON.
fn value_name(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

pub(crate) fn extra(opaque: &Opaque) -> Result<Map<String, Value>> {
    if opaque.is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_str(opaque.as_str()) {
        Ok(Value::Object(map)) => Ok(map),
        _ => Err("opaque data is not a JSON object".into()),
    }
}

/// Scene-level data the domain doesn't model, kept in `Scene::opaque`.
fn scene_opaque(doc: &MapDocument) -> Opaque {
    let nothing_to_keep = doc.schema_version == SCHEMA_VERSION
        && doc.extra.is_empty()
        && doc.grid.extra.is_empty()
        && doc.bounds.extra.is_empty();
    if nothing_to_keep {
        return Opaque::default();
    }
    let parts = json!({
        "schemaVersion": doc.schema_version,
        "map": doc.extra,
        "grid": doc.grid.extra,
        "bounds": doc.bounds.extra,
    });
    Opaque::new(parts.to_string())
}

/// Reads one part of [`scene_opaque`] (empty if the scene was created in MapSloth).
fn scene_part(scene: &Scene, key: &str) -> Result<Map<String, Value>> {
    let parts = extra(&scene.opaque)?;
    match parts.get(key) {
        None => Ok(Map::new()),
        Some(Value::Object(m)) => Ok(m.clone()),
        Some(_) => Err(format!("opaque part {key} is not an object")),
    }
}

/// Level ids from their UUID texts.
fn level_set(texts: &[String]) -> Result<Vec<LevelId>> {
    texts.iter().map(|t| Ok(LevelId(id(t, "level")?))).collect()
}

fn level_texts(levels: &[LevelId]) -> Vec<String> {
    levels.iter().map(|l| uuid(l.0)).collect()
}

/// Reads a map: its levels (ADR-0032), or the flat form of a map with one
/// level. It opens on the level it was saved on, else on the ground level
/// (ADR-0088).
pub fn to_domain(doc: MapDocument) -> Result<Scene> {
    if doc.levels.is_empty() {
        return flat_to_domain(doc);
    }
    let mut levels = Vec::with_capacity(doc.levels.len());
    for l in &doc.levels {
        // Each level's art goes through the flat mapping on its own.
        let mut part = doc.clone();
        part.levels = Vec::new();
        part.layers = l.layers.clone();
        part.objects = l.objects.clone();
        part.fills = l.fills.clone();
        part.terrain = l.terrain.clone();
        part.fluids = l.fluids.clone();
        part.paths = l.paths.clone();
        let mut art = flat_to_domain(part)?.take_current_level();
        art.info = LevelInfo {
            id: LevelId(id(&l.id, "level")?),
            name: l.name.clone(),
            elevation: l.elevation,
            height: l.height,
        };
        art.opaque = opaque(l.extra.clone());
        levels.push(art);
    }
    let mut base = doc;
    base.levels = Vec::new();
    base.layers.clear();
    base.objects.clear();
    base.fills.clear();
    base.terrain = None;
    base.fluids.clear();
    base.paths.clear();
    let saved_on = base.current_level.take();
    let mut scene = flat_to_domain(base)?;
    let index = saved_on
        .and_then(|saved| {
            let saved = LevelId(id(&saved, "current level").ok()?);
            levels.iter().position(|l| l.info.id == saved)
        })
        .or_else(|| ground_level(&levels))
        .ok_or_else(|| "a map without levels".to_string())?;
    let current = levels.remove(index);
    scene.put_current_level(current);
    scene.other_levels = levels;
    scene.level_index = index;
    Ok(scene)
}

/// The level a map without a saved one opens on: the lowest at or above
/// the ground (as Foundry's `initialLevel`), else the first.
fn ground_level(levels: &[Level]) -> Option<usize> {
    levels
        .iter()
        .enumerate()
        .filter(|(_, l)| l.info.elevation >= 0.0)
        .min_by(|(_, a), (_, b)| a.info.elevation.total_cmp(&b.info.elevation))
        .map(|(i, _)| i)
        .or((!levels.is_empty()).then_some(0))
}

/// Writes a map: the flat form if it has one plain level, else `levels`
/// and the level it is on.
pub fn to_document(scene: &Scene) -> Result<MapDocument> {
    let plain = scene.other_levels.is_empty()
        && scene.level == LevelInfo::ground()
        && scene.level_opaque.is_empty();
    if plain {
        let mut doc = flat_to_document(scene)?;
        // One level: level sets say nothing.
        for w in &mut doc.walls {
            w.levels.clear();
        }
        for l in &mut doc.lights {
            l.levels.clear();
        }
        for n in &mut doc.notes {
            n.levels.clear();
        }
        for p in &mut doc.portals {
            p.levels.clear();
            if let Some(b) = &mut p.b {
                b.level = None;
            }
        }
        return Ok(doc);
    }
    let mut levels = Vec::new();
    let order: Vec<LevelId> = scene.levels().iter().map(|l| l.id).collect();
    for level_id in order {
        let mut view = scene.clone();
        if level_id != view.level.id {
            let index = view
                .other_levels
                .iter()
                .position(|l| l.info.id == level_id)
                .ok_or_else(|| "level lost while saving".to_string())?;
            let art = view.other_levels.remove(index);
            view.put_current_level(art);
        }
        let part = flat_to_document(&view)?;
        levels.push(LevelDto {
            id: uuid(view.level.id.0),
            name: view.level.name.clone(),
            elevation: view.level.elevation,
            height: view.level.height,
            layers: part.layers,
            objects: part.objects,
            fills: part.fills,
            terrain: part.terrain,
            fluids: part.fluids,
            paths: part.paths,
            extra: extra(&view.level_opaque)?,
        });
    }
    let mut doc = flat_to_document(scene)?;
    doc.layers.clear();
    doc.objects.clear();
    doc.fills.clear();
    doc.terrain = None;
    doc.fluids.clear();
    doc.paths.clear();
    doc.levels = levels;
    doc.current_level = Some(uuid(scene.level.id.0));
    Ok(doc)
}

fn flat_to_domain(mut doc: MapDocument) -> Result<Scene> {
    // `ambient.darkness` is modeled; the rest of `ambient` (color) stays opaque.
    let mut darkness = 0.0;
    if let Some(Value::Object(mut ambient)) = doc.extra.shift_remove("ambient") {
        darkness = ambient
            .shift_remove("darkness")
            .and_then(|d| d.as_f64())
            .unwrap_or(0.0)
            .clamp(0.0, 1.0);
        if !ambient.is_empty() {
            doc.extra.insert("ambient".into(), Value::Object(ambient));
        }
    }
    let grid = Grid {
        kind: match doc.grid.kind.as_str() {
            "square" => GridKind::Square,
            "hex-row" => GridKind::HexRow,
            "hex-col" => GridKind::HexColumn,
            "none" => GridKind::None,
            other => return Err(format!("unknown grid type {other:?}")),
        },
        cell_size: doc.grid.cell_size,
        unit: match doc.grid.unit.as_str() {
            "ft" => DistanceUnit::Feet,
            "m" => DistanceUnit::Meters,
            other => DistanceUnit::Other(other.to_string()),
        },
    };
    let layers = doc.layers.iter().map(layer).collect::<Result<Vec<_>>>()?;
    let objects = doc.objects.iter().map(object).collect::<Result<Vec<_>>>()?;
    let fills = doc.fills.iter().map(fill).collect::<Result<Vec<_>>>()?;
    let walls = doc.walls.iter().map(wall).collect::<Result<Vec<_>>>()?;
    let doors = doc.doors.iter().map(door).collect::<Result<Vec<_>>>()?;
    let lights = doc.lights.iter().map(light).collect::<Result<Vec<_>>>()?;
    let notes = doc.notes.iter().map(note).collect::<Result<Vec<_>>>()?;
    let paints = doc
        .layers
        .iter()
        .flat_map(|l| l.paints.iter().map(move |p| (l, p)))
        .map(|(l, p)| {
            Ok(Paint {
                id: PaintId(id(&p.id, "paint")?),
                layer: LayerId(id(&l.id, "layer")?),
                above: p
                    .above
                    .as_deref()
                    .map(|a| id(a, "object").map(ObjectId))
                    .transpose()?,
                terrain: terrain(&p.terrain)?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let terrain = doc.terrain.as_ref().map(terrain).transpose()?;
    let mut fluids = doc.fluids.iter().map(fluid).collect::<Result<Vec<_>>>()?;
    let mut paths = doc.paths.iter().map(path).collect::<Result<Vec<_>>>()?;
    // On a layer that isn't there they wouldn't show: back to the ground.
    let on = fluids.iter_mut().map(|f| &mut f.layer);
    for layer in on.chain(paths.iter_mut().map(|p| &mut p.layer)) {
        *layer = layer.filter(|id| layers.iter().any(|l| l.id == *id));
    }
    let portals = doc.portals.iter().map(portal).collect::<Result<Vec<_>>>()?;
    let (width, height) = (doc.bounds.width, doc.bounds.height);
    if !(1.0..=MAX_MAP_CELLS).contains(&width) || !(1.0..=MAX_MAP_CELLS).contains(&height) {
        return Err(format!(
            "the map is {width} × {height} cells (it must be 1 to {MAX_MAP_CELLS} along each side)"
        ));
    }
    let mut scene = Scene::new(
        SceneId(id(&doc.id, "map")?),
        doc.name.clone(),
        grid,
        Point::new(doc.bounds.width, doc.bounds.height),
        layers,
    );
    scene.objects = objects;
    scene.fills = fills;
    scene.walls = walls;
    scene.doors = doors;
    scene.lights = lights;
    scene.notes = notes;
    scene.terrain = terrain;
    scene.paints = paints;
    scene.fluids = fluids;
    scene.paths = paths;
    scene.portals = portals;
    scene.darkness = darkness;
    scene.opaque = scene_opaque(&doc);
    Ok(scene)
}

fn flat_to_document(scene: &Scene) -> Result<MapDocument> {
    let parts = extra(&scene.opaque)?;
    let schema_version = parts
        .get("schemaVersion")
        .and_then(Value::as_str)
        .unwrap_or(SCHEMA_VERSION)
        .to_string();
    Ok(MapDocument {
        schema_version,
        id: uuid(scene.id.0),
        name: scene.name.clone(),
        grid: GridDto {
            kind: match scene.grid.kind {
                GridKind::Square => "square",
                GridKind::HexRow => "hex-row",
                GridKind::HexColumn => "hex-col",
                GridKind::None => "none",
            }
            .into(),
            cell_size: scene.grid.cell_size,
            unit: match &scene.grid.unit {
                DistanceUnit::Feet => "ft".into(),
                DistanceUnit::Meters => "m".into(),
                DistanceUnit::Other(u) => u.clone(),
            },
            extra: scene_part(scene, "grid")?,
        },
        bounds: BoundsDto {
            width: scene.size.x,
            height: scene.size.y,
            extra: scene_part(scene, "bounds")?,
        },
        layers: scene
            .layers
            .iter()
            .map(|l| layer_dto(l, scene.paints_on(l.id)))
            .collect::<Result<_>>()?,
        objects: scene
            .objects
            .iter()
            .map(object_dto)
            .collect::<Result<_>>()?,
        walls: scene.walls.iter().map(wall_dto).collect::<Result<_>>()?,
        doors: scene.doors.iter().map(door_dto).collect::<Result<_>>()?,
        lights: scene.lights.iter().map(light_dto).collect::<Result<_>>()?,
        notes: scene.notes.iter().map(note_dto).collect::<Result<_>>()?,
        fluids: scene.fluids.iter().map(fluid_dto).collect::<Result<_>>()?,
        portals: scene
            .portals
            .iter()
            .map(portal_dto)
            .collect::<Result<_>>()?,
        paths: scene.paths.iter().map(path_dto).collect::<Result<_>>()?,
        levels: Vec::new(),
        current_level: None,
        terrain: scene.terrain.as_ref().map(terrain_dto).transpose()?,
        fills: scene.fills.iter().map(fill_dto).collect::<Result<_>>()?,
        extra: map_extra(scene)?,
    })
}

/// `[x, y]` pairs as points.
fn points_of(points: &[[f64; 2]]) -> Vec<Point> {
    points.iter().map(|p| Point::new(p[0], p[1])).collect()
}

fn layer(l: &LayerDto) -> Result<Layer> {
    let kind = match l.kind.as_str() {
        "raster" => LayerKind::Raster,
        "vector" => LayerKind::Vector,
        "objects" => LayerKind::Objects,
        "overhead" => LayerKind::Overhead,
        "gm" => LayerKind::Gm,
        other => return Err(format!("unknown layer kind {other:?}")),
    };
    Ok(Layer {
        id: LayerId(id(&l.id, "layer")?),
        name: l.name.clone(),
        kind,
        visible: l.visible,
        opacity: l.opacity,
        // Absent: the kind's default (ADR-0084).
        tiles: l.tiles.unwrap_or(Layer::tiles_by_default(kind)),
        locked: l.locked,
        opaque: opaque(l.extra.clone()),
    })
}

fn object(o: &ObjectDto) -> Result<PlacedObject> {
    Ok(PlacedObject {
        id: ObjectId(id(&o.id, "object")?),
        layer: LayerId(id(&o.layer, "layer")?),
        asset: ContentHash::parse(&o.asset)
            .ok_or_else(|| format!("invalid asset hash {:?}", o.asset))?,
        transform: Transform {
            position: Point::new(o.pos[0], o.pos[1]),
            rotation: o.rotation,
            scale: Point::new(o.scale[0], o.scale[1]),
            mirror: o.mirror,
        },
        appearance: appearance(&o.extra),
        clip: o
            .clip
            .as_ref()
            .filter(|c| c.len() >= 3)
            .map(|c| points_of(c)),
        opaque: opaque(with_appearance(o.extra.clone(), &Appearance::default())),
    })
}

fn fill(f: &FillDto) -> Result<Fill> {
    Ok(Fill {
        id: FillId(id(&f.id, "fill")?),
        layer: LayerId(id(&f.layer, "layer")?),
        polygon: points_of(&f.polygon),
        texture: ContentHash::parse(&f.texture)
            .ok_or_else(|| format!("invalid texture hash {:?}", f.texture))?,
        scale: f.scale,
        rotation: f.rotation,
        shade: f.shade.clamp(0.0, 1.0),
        tint: f.tint.as_deref().and_then(Color::from_hex),
        opaque: opaque(f.extra.clone()),
    })
}

fn wall(w: &WallDto) -> Result<Wall> {
    let mut rest = wall_extra(w);
    let (one_way, proximity) = wall_senses(&mut rest);
    Ok(Wall {
        id: WallId(id(&w.id, "wall")?),
        points: points_of(&w.points),
        blocks: Blocking {
            movement: block(&w.blocks.movement)?,
            sight: block(&w.blocks.sight)?,
            light: block(&w.blocks.light)?,
            sound: block(&w.blocks.sound)?,
        },
        levels: level_set(&w.levels)?,
        style: w.style.as_deref().and_then(ContentHash::parse),
        thickness: w.thickness.filter(|t| t.is_finite() && *t > 0.0),
        shadow: w.shadow,
        one_way,
        proximity,
        opaque: {
            let one_way = rest.get("oneWay").map(value_name);
            let proximity = rest
                .get("proximity")
                .map(|p| p.get("mode").map_or_else(|| value_name(p), value_name));
            opaque_with_unknown(
                rest,
                &[(Wall::ONE_WAY, one_way), (Wall::PROXIMITY, proximity)],
            )
        },
    })
}

/// A wall's one-way side (`oneWay`: `left`/`right`, absent or `null`:
/// both) and proximity (`proximity`: `mode` `near`/`far`, `distance` in
/// grid units), taken out of its extra fields (ADR-0083). Values not
/// understood stay where they are, unmodelled.
fn wall_senses(extra: &mut Map<String, Value>) -> (Option<OneWay>, Option<Proximity>) {
    let one_way = match extra.get("oneWay") {
        Some(Value::String(s)) if s == "left" => Some(OneWay::Left),
        Some(Value::String(s)) if s == "right" => Some(OneWay::Right),
        _ => None,
    };
    // `null` is both sides, like leaving it out.
    if one_way.is_some() || extra.get("oneWay") == Some(&Value::Null) {
        extra.shift_remove("oneWay");
    }
    let proximity = extra.get("proximity").and_then(|p| {
        let mode = match p.get("mode").and_then(Value::as_str)? {
            "near" => ProximityMode::Near,
            "far" => ProximityMode::Far,
            _ => return None,
        };
        let distance = p.get("distance").and_then(Value::as_f64)?;
        (distance.is_finite() && distance > 0.0).then_some(Proximity { mode, distance })
    });
    if proximity.is_some() {
        extra.shift_remove("proximity");
    }
    (one_way, proximity)
}

/// The door's image (`assets.closed`) and animation (`animation`), taken
/// out of its other fields (ADR-0066).
fn door_art(extra: &mut Map<String, Value>) -> (Option<ContentHash>, DoorAnimation) {
    let art = extra
        .get_mut("assets")
        .and_then(Value::as_object_mut)
        .and_then(|a| a.shift_remove("closed"))
        .and_then(|v| v.as_str().and_then(ContentHash::parse));
    if extra
        .get("assets")
        .and_then(Value::as_object)
        .is_some_and(Map::is_empty)
    {
        extra.shift_remove("assets");
    }
    let animation = extra
        .shift_remove("animation")
        .map(|a| DoorAnimation {
            style: match a.get("type").and_then(Value::as_str) {
                Some("slide") => OpenStyle::Slide,
                Some("ascend") => OpenStyle::Ascend,
                Some("descend") => OpenStyle::Descend,
                Some("swivel") => OpenStyle::Swivel,
                _ => OpenStyle::Swing,
            },
            double: a.get("double").and_then(Value::as_bool).unwrap_or(false),
            ..DoorAnimation::default()
        })
        .unwrap_or_default();
    let (hinge, side) = door_swing(extra);
    (
        art,
        DoorAnimation {
            hinge,
            side,
            ..animation
        },
    )
}

/// The door's hinge end and swing side (`swing.hinge`, `swing.side`, ADR-0069),
/// taken out of `swing` (its other keys, such as `arc`, stay).
fn door_swing(extra: &mut Map<String, Value>) -> (Hinge, SwingSide) {
    let Some(swing) = extra.get_mut("swing").and_then(Value::as_object_mut) else {
        return Default::default();
    };
    let hinge = match swing.shift_remove("hinge").as_ref().and_then(Value::as_str) {
        Some("end") => Hinge::End,
        _ => Hinge::Start,
    };
    let side = match swing.shift_remove("side").as_ref().and_then(Value::as_str) {
        Some("left") => SwingSide::Left,
        _ => SwingSide::Right,
    };
    if swing.is_empty() {
        extra.shift_remove("swing");
    }
    (hinge, side)
}

/// Writes the door's hinge and swing side into `swing` (if not the
/// defaults, or `swing` is there anyway).
fn door_swing_dto(extra: &mut Map<String, Value>, a: &DoorAnimation) {
    let default = a.hinge == Hinge::Start && a.side == SwingSide::Right;
    if default && !extra.contains_key("swing") {
        return;
    }
    let swing = extra
        .entry("swing")
        .or_insert_with(|| Value::Object(Map::new()));
    if let Some(s) = swing.as_object_mut() {
        let hinge = match a.hinge {
            Hinge::Start => "start",
            Hinge::End => "end",
        };
        let side = match a.side {
            SwingSide::Right => "right",
            SwingSide::Left => "left",
        };
        s.insert("hinge".into(), Value::String(hinge.into()));
        s.insert("side".into(), Value::String(side.into()));
    }
}

fn door(d: &DoorDto) -> Result<Door> {
    let mut rest = d.extra.clone();
    let (art, animation) = door_art(&mut rest);
    let sound = door_sound(&mut rest);
    Ok(Door {
        id: DoorId(id(&d.id, "door")?),
        wall: WallId(id(&d.wall, "wall")?),
        segment: d.segment,
        span: (d.span[0], d.span[1]),
        kind: match d.kind.as_str() {
            "door" => DoorKind::Door,
            "secret" => DoorKind::Secret,
            "window" => DoorKind::Window,
            "portcullis" => DoorKind::Portcullis,
            "gate" => DoorKind::Gate,
            other => return Err(format!("unknown door type {other:?}")),
        },
        state: match d.state.as_str() {
            "closed" => DoorState::Closed,
            "open" => DoorState::Open,
            "locked" => DoorState::Locked,
            "jammed" => DoorState::Jammed,
            "broken" => DoorState::Broken,
            other => return Err(format!("unknown door state {other:?}")),
        },
        art,
        animation,
        sound,
        opaque: {
            let unknown = rest
                .get("sounds")
                .and_then(|s| s.get("preset"))
                .map(value_name);
            opaque_with_unknown(rest, &[(Door::SOUND, unknown)])
        },
    })
}

/// The door's sound preset (`sounds.preset`, ADR-0081), taken out of
/// `sounds` (its other keys, such as `open`/`close` audio, stay); an
/// unknown name is kept as it is, unmodelled.
fn door_sound(extra: &mut Map<String, Value>) -> Option<DoorSound> {
    let sounds = extra.get_mut("sounds").and_then(Value::as_object_mut)?;
    let sound = sounds
        .get("preset")
        .and_then(Value::as_str)
        .and_then(DoorSound::from_key)?;
    sounds.shift_remove("preset");
    if sounds.is_empty() {
        extra.shift_remove("sounds");
    }
    Some(sound)
}

fn light(l: &LightDto) -> Result<Light> {
    let mut rest = l.extra.clone();
    let animation = light_animation(&mut rest);
    Ok(Light {
        id: LightId(id(&l.id, "light")?),
        position: Point::new(l.pos[0], l.pos[1]),
        bright: l.bright,
        dim: l.dim,
        color: Color::from_hex(&l.color)
            .ok_or_else(|| format!("invalid light color {:?}", l.color))?,
        intensity: l.intensity,
        angle: l.angle.clamp(1.0, FULL_CIRCLE),
        rotation: l.rotation.rem_euclid(360.0),
        on: match l.state.as_str() {
            "on" => true,
            "off" => false,
            other => return Err(format!("unknown light state {other:?}")),
        },
        levels: level_set(&l.levels)?,
        animation,
        opaque: {
            let unknown = rest
                .get("animation")
                .map(|a| a.get("type").map_or_else(|| value_name(a), value_name));
            opaque_with_unknown(rest, &[(Light::ANIMATION, unknown)])
        },
    })
}

/// A light's animation (`animation`: `type`, `speed` 0–10, `intensity`
/// 1–10; ADR-0082), taken out of the extra fields. `none` is no
/// animation, `flicker` (an early name) is Foundry's flickering light; an
/// unknown type stays as it is, unmodelled.
fn light_animation(extra: &mut Map<String, Value>) -> Option<LightAnimation> {
    let a = extra.get("animation")?;
    let kind = match a.get("type").and_then(Value::as_str)? {
        "none" => {
            extra.shift_remove("animation");
            return None;
        }
        "flicker" => LightAnimationKind::Torch,
        key => LightAnimationKind::from_key(key)?,
    };
    let level = |key: &str, default: f64| {
        let v = a.get(key).and_then(Value::as_f64).unwrap_or(default);
        v.round().clamp(0.0, 10.0) as u8
    };
    let animation = LightAnimation {
        kind,
        speed: level("speed", 5.0),
        intensity: level("intensity", 5.0),
    }
    .clamped();
    extra.shift_remove("animation");
    Some(animation)
}

fn note(n: &NoteDto) -> Result<Note> {
    Ok(Note {
        id: NoteId(id(&n.id, "note")?),
        key: n.key.clone(),
        position: Point::new(n.pos[0], n.pos[1]),
        title: n.title.clone(),
        read_aloud: n.read_aloud.clone(),
        gm_notes: n.gm_notes.clone(),
        levels: level_set(&n.levels)?,
        opaque: opaque(n.extra.clone()),
    })
}

/// The layer a path or liquid is on (none: the ground).
fn on_layer(layer: Option<&str>) -> Result<Option<LayerId>> {
    layer.map(|l| id(l, "layer").map(LayerId)).transpose()
}

fn fluid(f: &FluidDto) -> Result<Fluid> {
    Ok(Fluid {
        id: FluidId(id(&f.id, "fluid")?),
        layer: on_layer(f.layer.as_deref())?,
        kind: match f.kind.as_str() {
            "water" => FluidKind::Water,
            "lava" => FluidKind::Lava,
            "swamp" => FluidKind::Swamp,
            "acid" => FluidKind::Acid,
            other => FluidKind::Custom(other.to_string()),
        },
        polygon: points_of(&f.polygon),
        holes: f.holes.iter().map(|h| points_of(h)).collect(),
        depth: f.depth,
        flow: f.flow.as_ref().map(|fl| Flow {
            direction: Point::new(fl.dir[0], fl.dir[1]),
            speed: fl.speed,
            opaque: opaque(fl.extra.clone()),
        }),
        gameplay: f.gameplay.clone(),
        opaque: opaque(f.extra.clone()),
    })
}

fn path(p: &PathDto) -> Result<Path> {
    Ok(Path {
        id: PathId(id(&p.id, "path")?),
        layer: on_layer(p.layer.as_deref())?,
        points: points_of(&p.points),
        width: p.width,
        texture: ContentHash::parse(&p.texture)
            .ok_or_else(|| format!("invalid path texture {:?}", p.texture))?,
        closed: p.closed,
        smooth: p.smooth,
        fade: p.fade,
        opaque: opaque(p.extra.clone()),
    })
}

fn layer_dto<'a>(l: &Layer, paints: impl Iterator<Item = &'a Paint>) -> Result<LayerDto> {
    Ok(LayerDto {
        id: uuid(l.id.0),
        name: l.name.clone(),
        kind: match l.kind {
            LayerKind::Raster => "raster",
            LayerKind::Vector => "vector",
            LayerKind::Objects => "objects",
            LayerKind::Overhead => "overhead",
            LayerKind::Gm => "gm",
        }
        .into(),
        visible: l.visible,
        opacity: l.opacity,
        // Written only where it isn't the kind's default.
        tiles: (l.tiles != Layer::tiles_by_default(l.kind)).then_some(l.tiles),
        locked: l.locked,
        paints: paints
            .map(|p| {
                Ok(PaintDto {
                    id: uuid(p.id.0),
                    above: p.above.map(|a| uuid(a.0)),
                    terrain: terrain_dto(&p.terrain)?,
                    extra: Default::default(),
                })
            })
            .collect::<Result<_>>()?,
        extra: extra(&l.opaque)?,
    })
}

fn object_dto(o: &PlacedObject) -> Result<ObjectDto> {
    Ok(ObjectDto {
        id: uuid(o.id.0),
        layer: uuid(o.layer.0),
        asset: o.asset.as_str().to_string(),
        pos: [o.transform.position.x, o.transform.position.y],
        rotation: o.transform.rotation,
        scale: [o.transform.scale.x, o.transform.scale.y],
        mirror: o.transform.mirror,
        clip: o
            .clip
            .as_ref()
            .map(|c| c.iter().map(|p| [p.x, p.y]).collect()),
        extra: with_appearance(extra(&o.opaque)?, &o.appearance),
    })
}

fn wall_dto(w: &Wall) -> Result<WallDto> {
    let (mut extra, blocks_extra) = split_wall_extra(extra(&w.opaque)?);
    // A value from the file MapSloth didn't know goes back only while the
    // field wasn't set since (ADR-0089).
    if w.opaque.unknown(Wall::ONE_WAY).is_none() {
        extra.shift_remove("oneWay");
    }
    if w.opaque.unknown(Wall::PROXIMITY).is_none() {
        extra.shift_remove("proximity");
    }
    if let Some(side) = w.one_way {
        let side = match side {
            OneWay::Left => "left",
            OneWay::Right => "right",
        };
        extra.insert("oneWay".into(), Value::String(side.into()));
    }
    if let Some(p) = w.proximity {
        let mode = match p.mode {
            ProximityMode::Near => "near",
            ProximityMode::Far => "far",
        };
        extra.insert(
            "proximity".into(),
            json!({ "mode": mode, "distance": p.distance }),
        );
    }
    Ok(WallDto {
        id: uuid(w.id.0),
        points: w.points.iter().map(|p| [p.x, p.y]).collect(),
        blocks: BlocksDto {
            movement: block_name(w.blocks.movement).into(),
            sight: block_name(w.blocks.sight).into(),
            light: block_name(w.blocks.light).into(),
            sound: block_name(w.blocks.sound).into(),
            extra: blocks_extra,
        },
        levels: level_texts(&w.levels),
        style: w.style.as_ref().map(|h| h.as_str().to_string()),
        thickness: w.thickness,
        shadow: w.shadow,
        extra,
    })
}

fn door_dto(d: &Door) -> Result<DoorDto> {
    Ok(DoorDto {
        id: uuid(d.id.0),
        wall: uuid(d.wall.0),
        segment: d.segment,
        span: [d.span.0, d.span.1],
        kind: match d.kind {
            DoorKind::Door => "door",
            DoorKind::Secret => "secret",
            DoorKind::Window => "window",
            DoorKind::Portcullis => "portcullis",
            DoorKind::Gate => "gate",
        }
        .into(),
        state: match d.state {
            DoorState::Closed => "closed",
            DoorState::Open => "open",
            DoorState::Locked => "locked",
            DoorState::Jammed => "jammed",
            DoorState::Broken => "broken",
        }
        .into(),
        extra: {
            let mut extra = extra(&d.opaque)?;
            if let Some(h) = &d.art {
                let assets = extra
                    .entry("assets")
                    .or_insert_with(|| Value::Object(Map::new()));
                if let Some(a) = assets.as_object_mut() {
                    a.insert("closed".into(), Value::String(h.as_str().into()));
                }
                let style = match d.animation.style {
                    OpenStyle::Swing => "swing",
                    OpenStyle::Slide => "slide",
                    OpenStyle::Ascend => "ascend",
                    OpenStyle::Descend => "descend",
                    OpenStyle::Swivel => "swivel",
                };
                extra.insert(
                    "animation".into(),
                    json!({ "type": style, "double": d.animation.double }),
                );
            }
            door_swing_dto(&mut extra, &d.animation);
            if d.opaque.unknown(Door::SOUND).is_none()
                && let Some(sounds) = extra.get_mut("sounds").and_then(Value::as_object_mut)
            {
                sounds.shift_remove("preset");
                if sounds.is_empty() {
                    extra.shift_remove("sounds");
                }
            }
            if let Some(sound) = d.sound {
                let sounds = extra
                    .entry("sounds")
                    .or_insert_with(|| Value::Object(Map::new()));
                if let Some(s) = sounds.as_object_mut() {
                    s.insert("preset".into(), Value::String(sound.key().into()));
                }
            }
            extra
        },
    })
}

fn light_dto(l: &Light) -> Result<LightDto> {
    Ok(LightDto {
        id: uuid(l.id.0),
        pos: [l.position.x, l.position.y],
        bright: l.bright,
        dim: l.dim,
        color: l.color.to_hex(),
        intensity: l.intensity,
        angle: l.angle,
        rotation: l.rotation,
        state: if l.on { "on" } else { "off" }.into(),
        levels: level_texts(&l.levels),
        extra: {
            let mut extra = extra(&l.opaque)?;
            if l.opaque.unknown(Light::ANIMATION).is_none() {
                extra.shift_remove("animation");
            }
            if let Some(a) = l.animation {
                extra.insert(
                    "animation".into(),
                    json!({ "type": a.kind.key(), "speed": a.speed, "intensity": a.intensity }),
                );
            }
            extra
        },
    })
}

fn note_dto(n: &Note) -> Result<NoteDto> {
    Ok(NoteDto {
        id: uuid(n.id.0),
        key: n.key.clone(),
        pos: [n.position.x, n.position.y],
        title: n.title.clone(),
        read_aloud: n.read_aloud.clone(),
        gm_notes: n.gm_notes.clone(),
        levels: level_texts(&n.levels),
        extra: extra(&n.opaque)?,
    })
}

fn fluid_dto(f: &Fluid) -> Result<FluidDto> {
    let ring = |r: &[Point]| r.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>();
    Ok(FluidDto {
        id: uuid(f.id.0),
        layer: f.layer.map(|l| uuid(l.0)),
        polygon: ring(&f.polygon),
        holes: f.holes.iter().map(|h| ring(h)).collect(),
        kind: match &f.kind {
            FluidKind::Water => "water".into(),
            FluidKind::Lava => "lava".into(),
            FluidKind::Swamp => "swamp".into(),
            FluidKind::Acid => "acid".into(),
            FluidKind::Custom(name) => name.clone(),
        },
        depth: f.depth,
        flow: f
            .flow
            .as_ref()
            .map(|fl| {
                Ok::<_, String>(FlowDto {
                    dir: [fl.direction.x, fl.direction.y],
                    speed: fl.speed,
                    extra: extra(&fl.opaque)?,
                })
            })
            .transpose()?,
        gameplay: f.gameplay.clone(),
        extra: extra(&f.opaque)?,
    })
}

fn path_dto(p: &Path) -> Result<PathDto> {
    Ok(PathDto {
        id: uuid(p.id.0),
        layer: p.layer.map(|l| uuid(l.0)),
        points: p.points.iter().map(|q| [q.x, q.y]).collect(),
        width: p.width,
        texture: p.texture.as_str().to_string(),
        closed: p.closed,
        smooth: p.smooth,
        fade: p.fade,
        extra: extra(&p.opaque)?,
    })
}

fn fill_dto(f: &Fill) -> Result<FillDto> {
    Ok(FillDto {
        id: uuid(f.id.0),
        layer: uuid(f.layer.0),
        polygon: f.polygon.iter().map(|p| [p.x, p.y]).collect(),
        texture: f.texture.as_str().to_string(),
        scale: f.scale,
        rotation: f.rotation,
        shade: f.shade,
        tint: f.tint.map(Color::to_hex),
        extra: extra(&f.opaque)?,
    })
}

/// The map's unknown top-level fields plus `ambient.darkness`.
fn map_extra(scene: &Scene) -> Result<Map<String, Value>> {
    let mut extra = scene_part(scene, "map")?;
    if scene.darkness > 0.0 {
        let ambient = extra
            .entry("ambient")
            .or_insert_with(|| Value::Object(Map::new()));
        if let Value::Object(a) = ambient {
            a.insert("darkness".into(), json!(scene.darkness));
        }
    }
    Ok(extra)
}

fn terrain(t: &TerrainDto) -> Result<Terrain> {
    let bytes = base64::decode(&t.weights)
        .ok_or_else(|| "terrain weights are not valid base64".to_string())?;
    let samples = t.width as usize * t.height as usize;
    // One weight byte per slot per sample (ADR-0049): the bytes tell how
    // many slots there are; `slots` and `scales` name them.
    let count = bytes.len().checked_div(samples).unwrap_or(0);
    if samples == 0
        || bytes.len() != samples * count
        || !(1..=MAX_SLOTS).contains(&count)
        || t.slots.len() > count
        || t.samples_per_cell == 0
    {
        return Err(format!(
            "terrain of {} × {} samples has {} weight bytes and {} slots",
            t.width,
            t.height,
            bytes.len(),
            t.slots.len()
        ));
    }
    let mut slots = vec![None; count];
    for (slot, hash) in slots.iter_mut().zip(&t.slots) {
        *slot = match hash {
            Some(h) => Some(
                ContentHash::parse(h).ok_or_else(|| format!("invalid terrain texture {h:?}"))?,
            ),
            None => None,
        };
    }
    let mut scales = vec![1.0; count];
    for (s, v) in scales.iter_mut().zip(&t.scales) {
        *s = *v;
    }
    let mut colors = vec![None; count];
    for (c, v) in colors.iter_mut().zip(&t.colors) {
        *c = v.as_deref().and_then(Color::from_hex);
    }
    Ok(Terrain {
        slots,
        scales,
        colors,
        samples_per_cell: t.samples_per_cell,
        width: t.width,
        height: t.height,
        weights: bytes,
        opaque: opaque(t.extra.clone()),
    })
}

fn terrain_dto(t: &Terrain) -> Result<TerrainDto> {
    Ok(TerrainDto {
        slots: t
            .slots
            .iter()
            .map(|s| s.as_ref().map(|h| h.as_str().to_string()))
            .collect(),
        scales: t.scales.clone(),
        colors: if t.colors.iter().any(Option::is_some) {
            t.colors.iter().map(|c| c.map(Color::to_hex)).collect()
        } else {
            Vec::new()
        },
        samples_per_cell: t.samples_per_cell,
        width: t.width,
        height: t.height,
        weights: base64::encode(&t.weights),
        extra: extra(&t.opaque)?,
    })
}

/// Unknown fields of a portal's ends travel in its `Opaque` under these keys.
const A_EXTRA: &str = "_a";
const B_EXTRA: &str = "_b";

fn anchor(end: &PortalEndDto) -> Result<Anchor> {
    let anchor_id = end
        .id
        .as_deref()
        .ok_or_else(|| "a portal area has no id".to_string())?;
    let rect = end
        .shape
        .as_ref()
        .and_then(|s| s.get("rect"))
        .and_then(Value::as_array)
        .and_then(|r| r.iter().map(Value::as_f64).collect::<Option<Vec<f64>>>())
        .filter(|r| r.len() == 4)
        .ok_or_else(|| "only rectangular portal areas are supported".to_string())?;
    Ok(Anchor {
        id: AnchorId(id(anchor_id, "anchor")?),
        rect: Rect::spanning(
            Point::new(rect[0], rect[1]),
            Point::new(rect[0] + rect[2], rect[1] + rect[3]),
        ),
        facing: end.facing.unwrap_or(0.0),
        level: end
            .level
            .as_deref()
            .map(|l| id(l, "level").map(LevelId))
            .transpose()?,
        art: end
            .extra
            .get("asset")
            .and_then(Value::as_str)
            .and_then(ContentHash::parse),
    })
}

fn anchor_end(a: &Anchor, mut extra: Map<String, Value>) -> PortalEndDto {
    match &a.art {
        Some(h) => {
            extra.insert("asset".into(), Value::String(h.as_str().into()));
        }
        None => {
            extra.shift_remove("asset");
        }
    }
    let r = a.rect;
    PortalEndDto {
        id: Some(uuid(a.id.0)),
        scene: "self".into(),
        shape: Some(json!({ "rect": [r.min.x, r.min.y, r.max.x - r.min.x, r.max.y - r.min.y] })),
        facing: Some(a.facing),
        level: a.level.map(|l| uuid(l.0)),
        anchor: None,
        extra,
    }
}

fn text(v: Option<Value>) -> Option<String> {
    match v {
        Some(Value::String(s)) => Some(s),
        _ => None,
    }
}

fn portal(p: &PortalDto) -> Result<Portal> {
    let mut extra = p.extra.clone();
    let label = text(extra.shift_remove("label")).unwrap_or_default();
    if !p.a.extra.is_empty() {
        extra.insert(A_EXTRA.into(), Value::Object(p.a.extra.clone()));
    }
    let target = match &p.b {
        None => Target::None,
        Some(b) if b.scene == "self" => {
            if !b.extra.is_empty() {
                extra.insert(B_EXTRA.into(), Value::Object(b.extra.clone()));
            }
            Target::Here(anchor(b)?)
        }
        Some(b) => {
            let mut b_extra = b.extra.clone();
            let file = text(b_extra.shift_remove("file"));
            let target_label = text(b_extra.shift_remove("label")).unwrap_or_default();
            if !b_extra.is_empty() {
                extra.insert(B_EXTRA.into(), Value::Object(b_extra));
            }
            let linked = b
                .anchor
                .as_deref()
                .ok_or_else(|| "a map link has no anchor".to_string())?;
            Target::Elsewhere {
                scene: SceneId(id(&b.scene, "linked map")?),
                anchor: AnchorId(id(linked, "linked anchor")?),
                file,
                label: target_label,
            }
        }
    };
    Ok(Portal {
        id: PortalId(id(&p.id, "portal")?),
        label,
        anchor: anchor(&p.a)?,
        target,
        bidirectional: p.bidirectional,
        trigger: match p.trigger.as_str() {
            "enter" => Trigger::Enter,
            "interact" => Trigger::Interact,
            "gm" => Trigger::Gm,
            other => return Err(format!("unknown portal trigger {other:?}")),
        },
        elevation_change: p.elevation_change,
        active: match p.state.as_str() {
            "active" => true,
            "dormant" => false,
            other => return Err(format!("unknown portal state {other:?}")),
        },
        levels: level_set(&p.levels)?,
        opaque: opaque(extra),
    })
}

fn portal_dto(p: &Portal) -> Result<PortalDto> {
    let mut extra = extra(&p.opaque)?;
    let part = |extra: &mut Map<String, Value>, key: &str| match extra.shift_remove(key) {
        Some(Value::Object(m)) => m,
        _ => Map::new(),
    };
    let a_extra = part(&mut extra, A_EXTRA);
    let mut b_extra = part(&mut extra, B_EXTRA);
    if !p.label.is_empty() {
        extra.insert("label".into(), Value::String(p.label.clone()));
    }
    let b = match &p.target {
        Target::None => None,
        Target::Here(anchor) => Some(anchor_end(anchor, b_extra)),
        Target::Elsewhere {
            scene,
            anchor,
            file,
            label,
        } => {
            if let Some(f) = file {
                b_extra.insert("file".into(), Value::String(f.clone()));
            }
            if !label.is_empty() {
                b_extra.insert("label".into(), Value::String(label.clone()));
            }
            Some(PortalEndDto {
                id: None,
                scene: uuid(scene.0),
                shape: None,
                facing: None,
                level: None,
                anchor: Some(uuid(anchor.0)),
                extra: b_extra,
            })
        }
    };
    Ok(PortalDto {
        id: uuid(p.id.0),
        a: anchor_end(&p.anchor, a_extra),
        b,
        bidirectional: p.bidirectional,
        trigger: match p.trigger {
            Trigger::Enter => "enter",
            Trigger::Interact => "interact",
            Trigger::Gm => "gm",
        }
        .into(),
        elevation_change: p.elevation_change,
        state: if p.active { "active" } else { "dormant" }.into(),
        levels: level_texts(&p.levels),
        extra,
    })
}

fn block(value: &str) -> Result<Block> {
    match value {
        "none" => Ok(Block::None),
        "limited" => Ok(Block::Limited),
        "full" => Ok(Block::Full),
        other => Err(format!("unknown blocking value {other:?}")),
    }
}

fn block_name(block: Block) -> &'static str {
    match block {
        Block::None => "none",
        Block::Limited => "limited",
        Block::Full => "full",
    }
}

/// Key under which unknown fields of a wall's `blocks` travel in its `Opaque`.
const BLOCKS_EXTRA: &str = "blocks";

/// A wall's unknown fields, with unknown `blocks` fields nested under
/// [`BLOCKS_EXTRA`] (a wall has no top-level `blocks` besides the typed one).
fn wall_extra(w: &WallDto) -> Map<String, Value> {
    let mut extra = w.extra.clone();
    // A style that isn't a content hash (e.g. a typed style of a later
    // version) is kept as it was.
    if let Some(style) = w
        .style
        .as_deref()
        .filter(|s| ContentHash::parse(s).is_none())
    {
        extra.insert("style".into(), Value::String(style.into()));
    }
    if !w.blocks.extra.is_empty() {
        extra.insert(BLOCKS_EXTRA.into(), Value::Object(w.blocks.extra.clone()));
    }
    extra
}

/// Splits [`wall_extra`] back into wall and `blocks` fields.
fn split_wall_extra(mut extra: Map<String, Value>) -> (Map<String, Value>, Map<String, Value>) {
    let blocks = match extra.shift_remove(BLOCKS_EXTRA) {
        Some(Value::Object(m)) => m,
        _ => Map::new(),
    };
    (extra, blocks)
}

/// Reads `tint` and `colorMask.primary` from an object's extra fields.
fn appearance(extra: &Map<String, Value>) -> Appearance {
    let color = |v: Option<&Value>| v.and_then(Value::as_str).and_then(Color::from_hex);
    Appearance {
        tint: color(extra.get("tint")),
        mask_color: color(extra.get("colorMask").and_then(|m| m.get("primary"))),
    }
}

/// Writes `appearance` into an object's extra fields, keeping every other
/// field (e.g. additional `colorMask` entries). With the default appearance
/// it strips the modeled fields, so `Opaque` never holds a stale copy.
fn with_appearance(mut extra: Map<String, Value>, appearance: &Appearance) -> Map<String, Value> {
    match appearance.tint {
        Some(c) => {
            extra.insert("tint".into(), Value::String(c.to_hex()));
        }
        None => {
            extra.shift_remove("tint");
        }
    }
    let mut mask = match extra.shift_remove("colorMask") {
        Some(Value::Object(m)) => m,
        _ => Map::new(),
    };
    match appearance.mask_color {
        Some(c) => {
            mask.insert("primary".into(), Value::String(c.to_hex()));
        }
        None => {
            mask.shift_remove("primary");
        }
    }
    if !mask.is_empty() {
        extra.insert("colorMask".into(), Value::Object(mask));
    }
    extra
}
