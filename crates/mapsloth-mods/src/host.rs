//! What mods can call: the host's side of `wit/mods.wit`.
//!
//! Everything a mod hands over is checked like an assistant's input
//! (`limits`): numbers in range, not too many points, known assets' hashes.

use mapsloth_application::{
    doors::{self, DoorLook},
    editor::SceneEditor,
    fills, fluids, ground, lights, limits, notes, paths, portals,
    ports::{ASSET_PIXELS_PER_CELL, AssetLibrary, AssetQuery, AssetSummary, IdGenerator},
    selection::Element,
    walls::{self, WallLook, WallSnap},
};
use mapsloth_domain::{
    color::{self, Appearance},
    command::{
        AddLightCommand, AddPortalCommand, Command, CommandError, MAX_MAP_CELLS,
        PlaceObjectCommand, RemoveObjectCommand, ResizeMapCommand, SwitchLevelCommand,
        TransformObjectCommand,
    },
    door,
    fill::Fill,
    fluid::{Fluid, FluidKind},
    geometry::{self, Rect, Transform},
    id::{
        AnchorId, DoorId, FillId, FluidId, LayerId, LevelId, LightId, NoteId, ObjectId, PathId,
        PortalId, WallId,
    },
    level::LevelInfo,
    light::Light,
    note::Note,
    opaque::Opaque,
    path::Path,
    portal::{Anchor, Portal, Target, Trigger},
    scene::{ContentHash, DistanceUnit, Layer, PlacedObject, Scene},
    terrain::Surface,
    wall::{Block, Blocking, Wall, closest_on_segment},
};
use mapsloth_plugin_api::Capability;
use wasmtime::component::{HasSelf, Linker, bindgen};

use crate::live::{State, Work};

bindgen!({ path: "wit", world: "everything" });

use mapsloth::mods::{assets, canvas, log, map_edit, map_read, types};

/// What a mod's tool shows, until it shows something else.
#[derive(Default)]
pub struct Canvas {
    pub shapes: Vec<canvas::Shape>,
    pub widgets: Vec<canvas::Widget>,
    /// The status bar's line, until it is passed on.
    pub said: Option<String>,
}

/// The most assets a search returns.
const LARGEST_SEARCH: u32 = 500;
/// The most shapes and widgets a tool shows.
const MOST_SHAPES: usize = 2_000;
const MOST_WIDGETS: usize = 100;
/// The longest text a note or a message may be, in characters.
const LONGEST_TEXT: usize = 20_000;

/// Links the interfaces `granted` stands for, and those that need nothing.
pub fn link(linker: &mut Linker<State>, granted: &[Capability]) -> wasmtime::Result<()> {
    types::add_to_linker::<_, HasSelf<_>>(linker, |s| s)?;
    log::add_to_linker::<_, HasSelf<_>>(linker, |s| s)?;
    canvas::add_to_linker::<_, HasSelf<_>>(linker, |s| s)?;
    for capability in granted {
        match capability {
            Capability::ReadMap => map_read::add_to_linker::<_, HasSelf<_>>(linker, |s| s)?,
            Capability::EditMap => map_edit::add_to_linker::<_, HasSelf<_>>(linker, |s| s)?,
            Capability::ReadAssets => assets::add_to_linker::<_, HasSelf<_>>(linker, |s| s)?,
        }
    }
    Ok(())
}

/// A UUID's usual text.
pub fn id_text(id: u128) -> String {
    let hex = format!("{id:032x}");
    let part = |range| hex.get(range).unwrap_or_default();
    [
        part(0..8),
        part(8..12),
        part(12..16),
        part(16..20),
        part(20..32),
    ]
    .join("-")
}

fn id_of(text: &str) -> Result<u128, String> {
    let hex: String = text.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 {
        return Err(format!("{text:?} is no id"));
    }
    u128::from_str_radix(&hex, 16).map_err(|_| format!("{text:?} is no id"))
}

fn out(p: geometry::Point) -> types::Point {
    types::Point { x: p.x, y: p.y }
}

fn all_out(points: &[geometry::Point]) -> Vec<types::Point> {
    points.iter().copied().map(out).collect()
}

fn text(e: impl ToString) -> String {
    e.to_string()
}

fn point(p: types::Point) -> Result<geometry::Point, String> {
    limits::point(geometry::Point::new(p.x, p.y)).map_err(text)
}

fn points(points: Vec<types::Point>, least: usize) -> Result<Vec<geometry::Point>, String> {
    if points.len() < least {
        return Err(format!("needs {least} points, not {}", points.len()));
    }
    limits::points(
        points
            .into_iter()
            .map(|p| geometry::Point::new(p.x, p.y))
            .collect(),
    )
    .map_err(text)
}

fn within(what: &'static str, value: f64, (min, max): (f64, f64)) -> Result<f64, String> {
    limits::within(what, value, min, max).map_err(text)
}

pub fn hash(asset: &str) -> Result<ContentHash, String> {
    ContentHash::parse(asset).ok_or_else(|| format!("{asset:?} is no asset"))
}

fn short(what: &str, text: String) -> Result<String, String> {
    if text.chars().count() > LONGEST_TEXT {
        return Err(format!("the {what} is too long"));
    }
    Ok(text)
}

fn color_in(c: types::Color) -> color::Color {
    let types::Color { r, g, b, a } = c;
    color::Color { r, g, b, a }
}

fn color_out(c: color::Color) -> types::Color {
    let color::Color { r, g, b, a } = c;
    types::Color { r, g, b, a }
}

fn block(stops: types::Stops) -> Block {
    match stops {
        types::Stops::Nothing => Block::None,
        types::Stops::Limited => Block::Limited,
        types::Stops::Everything => Block::Full,
    }
}

fn stops(block: Block) -> types::Stops {
    match block {
        Block::None => types::Stops::Nothing,
        Block::Limited => types::Stops::Limited,
        Block::Full => types::Stops::Everything,
    }
}

fn kind_in(kind: types::DoorKind) -> door::DoorKind {
    match kind {
        types::DoorKind::Door => door::DoorKind::Door,
        types::DoorKind::Secret => door::DoorKind::Secret,
        types::DoorKind::Window => door::DoorKind::Window,
        types::DoorKind::Portcullis => door::DoorKind::Portcullis,
        types::DoorKind::Gate => door::DoorKind::Gate,
    }
}

fn kind_out(kind: door::DoorKind) -> types::DoorKind {
    match kind {
        door::DoorKind::Door => types::DoorKind::Door,
        door::DoorKind::Secret => types::DoorKind::Secret,
        door::DoorKind::Window => types::DoorKind::Window,
        door::DoorKind::Portcullis => types::DoorKind::Portcullis,
        door::DoorKind::Gate => types::DoorKind::Gate,
    }
}

fn state_in(state: types::DoorState) -> door::DoorState {
    match state {
        types::DoorState::Closed => door::DoorState::Closed,
        types::DoorState::Open => door::DoorState::Open,
        types::DoorState::Locked => door::DoorState::Locked,
        types::DoorState::Jammed => door::DoorState::Jammed,
        types::DoorState::Broken => door::DoorState::Broken,
    }
}

fn state_out(state: door::DoorState) -> types::DoorState {
    match state {
        door::DoorState::Closed => types::DoorState::Closed,
        door::DoorState::Open => types::DoorState::Open,
        door::DoorState::Locked => types::DoorState::Locked,
        door::DoorState::Jammed => types::DoorState::Jammed,
        door::DoorState::Broken => types::DoorState::Broken,
    }
}

fn liquid_in(kind: types::LiquidKind) -> Result<FluidKind, String> {
    Ok(match kind {
        types::LiquidKind::Water => FluidKind::Water,
        types::LiquidKind::Lava => FluidKind::Lava,
        types::LiquidKind::Swamp => FluidKind::Swamp,
        types::LiquidKind::Acid => FluidKind::Acid,
        types::LiquidKind::Other(name) => FluidKind::Custom(short("liquid's name", name)?),
    })
}

fn liquid_out(kind: &FluidKind) -> types::LiquidKind {
    match kind {
        FluidKind::Water => types::LiquidKind::Water,
        FluidKind::Lava => types::LiquidKind::Lava,
        FluidKind::Swamp => types::LiquidKind::Swamp,
        FluidKind::Acid => types::LiquidKind::Acid,
        FluidKind::Custom(name) => types::LiquidKind::Other(name.clone()),
    }
}

fn paint_in(paint: types::Paint) -> Result<ground::GroundPaint, String> {
    Ok(match paint {
        types::Paint::Texture(asset) => ground::GroundPaint::Texture(hash(&asset)?),
        types::Paint::Color(color) => ground::GroundPaint::Color(color_in(color)),
    })
}

fn paint_out(paint: ground::GroundPaint) -> types::Paint {
    match paint {
        ground::GroundPaint::Texture(asset) => types::Paint::Texture(asset.as_str().into()),
        ground::GroundPaint::Color(color) => types::Paint::Color(color_out(color)),
    }
}

fn trigger_in(trigger: types::PortalTrigger) -> Trigger {
    match trigger {
        types::PortalTrigger::Enter => Trigger::Enter,
        types::PortalTrigger::Use => Trigger::Interact,
        types::PortalTrigger::Gm => Trigger::Gm,
    }
}

fn trigger_out(trigger: Trigger) -> types::PortalTrigger {
    match trigger {
        Trigger::Enter => types::PortalTrigger::Enter,
        Trigger::Interact => types::PortalTrigger::Use,
        Trigger::Gm => types::PortalTrigger::Gm,
    }
}

/// A portal's area as it goes onto the map, its level apart.
fn anchor_in(area: types::PortalArea, id: AnchorId) -> Result<(Anchor, Option<LevelId>), String> {
    let at = point(area.at)?;
    let side = |what, v| within(what, v, (0.05, MAX_MAP_CELLS));
    let (width, height) = (side("width", area.size.x)?, side("height", area.size.y)?);
    let anchor = Anchor {
        id,
        rect: Rect::spanning(at, geometry::Point::new(at.x + width, at.y + height)),
        facing: degrees(area.facing)?,
        level: None,
        art: area.image.as_deref().map(hash).transpose()?,
    };
    let level = area.level.as_deref().map(id_of).transpose()?;
    Ok((anchor, level.map(LevelId)))
}

fn anchor_out(anchor: &Anchor, level: Option<LevelId>) -> types::PortalArea {
    let Rect { min, max } = anchor.rect;
    types::PortalArea {
        at: out(min),
        size: types::Point {
            x: max.x - min.x,
            y: max.y - min.y,
        },
        level: level.map(|l| id_text(l.0)),
        image: anchor.art.as_ref().map(|a| a.as_str().into()),
        facing: anchor.facing,
    }
}

impl types::Host for State {}

impl log::Host for State {
    fn write(&mut self, line: String) {
        self.log.write(&line);
    }
}

impl canvas::Host for State {
    fn draw(&mut self, mut shapes: Vec<canvas::Shape>) {
        shapes.truncate(MOST_SHAPES);
        self.canvas.shapes = shapes;
    }

    fn show_panel(&mut self, mut widgets: Vec<canvas::Widget>) {
        widgets.truncate(MOST_WIDGETS);
        self.canvas.widgets = widgets;
    }

    fn say(&mut self, message: String) {
        self.canvas.said = Some(message.chars().take(LONGEST_TEXT).collect());
    }
}

impl Work {
    fn scene(&self) -> &Scene {
        self.elsewhere
            .as_ref()
            .unwrap_or_else(|| self.editor.scene())
    }
}

impl State {
    /// `list` of what the mod looks at (nothing outside a call).
    fn read<T>(&self, list: impl FnOnce(&Scene) -> Vec<T>) -> Vec<T> {
        self.work
            .as_ref()
            .map(|w| list(w.scene()))
            .unwrap_or_default()
    }

    /// An edit of the map with a new id at hand.
    fn edit<T, E: ToString>(
        &mut self,
        edit: impl FnOnce(&mut SceneEditor, &mut dyn IdGenerator) -> Result<T, E>,
    ) -> Result<T, String> {
        let work = self.work.as_mut().ok_or(NO_MAP)?;
        edit(&mut work.editor, self.outside.ids.as_mut()).map_err(text)
    }

    /// Paints the part of the ground `where_to` tells, `strength` of it.
    fn paint(
        &mut self,
        strength: f64,
        paint: Option<types::Paint>,
        where_to: impl FnOnce(&Scene) -> Result<ground::Cover, &'static str>,
    ) -> Result<(), String> {
        let strength = within("cover", strength, (0.0, 1.0))?;
        let paint = paint.map(paint_in).transpose()?;
        self.edit(|e, _| {
            if paint.as_ref().is_some_and(|p| ground::is_full_for(e, p)) {
                return Err("the ground has no room for another paint".to_owned());
            }
            let cover = where_to(e.scene())?;
            ground::paint(e, &cover, strength, paint.as_ref()).map_err(text)
        })
    }
}

impl map_read::Host for State {
    fn info(&mut self) -> types::MapInfo {
        let empty = types::MapInfo {
            name: String::new(),
            size: types::Point { x: 0.0, y: 0.0 },
            cell_size: 0.0,
            unit: String::new(),
            darkness: 0.0,
        };
        let Some(scene) = self.work.as_ref().map(Work::scene) else {
            return empty;
        };
        types::MapInfo {
            name: scene.name.clone(),
            size: out(scene.size),
            cell_size: scene.grid.cell_size,
            unit: unit(scene),
            darkness: scene.darkness,
        }
    }

    fn levels(&mut self) -> Vec<types::Level> {
        self.read(|s| {
            let level = |l: &LevelInfo| types::Level {
                id: id_text(l.id.0),
                name: l.name.clone(),
            };
            s.levels().into_iter().map(level).collect()
        })
    }

    fn current_level(&mut self) -> types::Id {
        let level = self.work.as_ref().map(|w| w.scene().level.id.0);
        id_text(level.unwrap_or_default())
    }

    fn look_at_level(&mut self, id: types::Id) -> Result<(), String> {
        let to = LevelId(id_of(&id)?);
        let work = self.work.as_mut().ok_or(NO_MAP)?;
        if work.editor.scene().level.id == to {
            work.elsewhere = None;
            return Ok(());
        }
        let mut scene = work.editor.scene().clone();
        SwitchLevelCommand { to }.apply(&mut scene).map_err(text)?;
        work.elsewhere = Some(scene);
        Ok(())
    }

    fn layers(&mut self) -> Vec<types::Layer> {
        self.read(|s| {
            let layer = |l: &Layer| types::Layer {
                id: id_text(l.id.0),
                name: l.name.clone(),
                visible: l.visible,
                locked: l.locked,
            };
            s.layers.iter().map(layer).collect()
        })
    }

    fn walls(&mut self) -> Vec<types::Wall> {
        self.read(|s| {
            let wall = |w: &Wall| types::Wall {
                id: id_text(w.id.0),
                wall: types::NewWall {
                    points: all_out(&w.points),
                    blocks: types::Blocking {
                        movement: stops(w.blocks.movement),
                        sight: stops(w.blocks.sight),
                        light: stops(w.blocks.light),
                        sound: stops(w.blocks.sound),
                    },
                    texture: w.style.as_ref().map(|t| t.as_str().into()),
                    thickness: w.thickness,
                    shadow: w.shadow,
                },
            };
            s.level_walls().map(wall).collect()
        })
    }

    fn doors(&mut self) -> Vec<types::Door> {
        self.read(|s| {
            let door = |d: &door::Door| {
                let (start, end) = d.endpoints(s.wall(d.wall)?)?;
                Some(types::Door {
                    id: id_text(d.id.0),
                    wall: id_text(d.wall.0),
                    start: out(start),
                    end: out(end),
                    kind: kind_out(d.kind),
                    state: state_out(d.state),
                })
            };
            s.level_doors().filter_map(door).collect()
        })
    }

    fn lights(&mut self) -> Vec<types::Light> {
        self.read(|s| {
            let light = |l: &Light| types::Light {
                id: id_text(l.id.0),
                light: types::NewLight {
                    at: out(l.position),
                    bright: l.bright,
                    dim: l.dim,
                    color: color_out(l.color),
                },
            };
            s.level_lights().map(light).collect()
        })
    }

    fn objects(&mut self) -> Vec<types::Object> {
        self.read(|s| {
            let object = |o: &PlacedObject| types::Object {
                id: id_text(o.id.0),
                object: types::NewObject {
                    asset: o.asset.as_str().into(),
                    at: out(o.transform.position),
                    scale: o.transform.scale.x,
                    rotation: o.transform.rotation,
                    mirrored: o.transform.mirror,
                    color: o.appearance.mask_color.or(o.appearance.tint).map(color_out),
                    layer: Some(id_text(o.layer.0)),
                },
            };
            s.objects.iter().map(object).collect()
        })
    }

    fn floors(&mut self) -> Vec<types::Floor> {
        self.read(|s| {
            let floor = |f: &Fill| types::Floor {
                id: id_text(f.id.0),
                floor: types::NewFloor {
                    outline: all_out(&f.polygon),
                    texture: f.texture.as_str().into(),
                    scale: f.scale,
                },
            };
            s.fills.iter().map(floor).collect()
        })
    }

    fn paths(&mut self) -> Vec<types::Path> {
        self.read(|s| {
            let path = |p: &Path| types::Path {
                id: id_text(p.id.0),
                path: types::NewPath {
                    points: all_out(&p.points),
                    texture: p.texture.as_str().into(),
                    width: p.width,
                },
            };
            s.paths.iter().map(path).collect()
        })
    }

    fn notes(&mut self) -> Vec<types::Note> {
        self.read(|s| {
            let note = |n: &Note| types::Note {
                id: id_text(n.id.0),
                note: types::NewNote {
                    at: out(n.position),
                    title: n.title.clone(),
                    text: n.gm_notes.clone(),
                },
            };
            s.level_notes().map(note).collect()
        })
    }

    fn liquids(&mut self) -> Vec<types::Liquid> {
        self.read(|s| {
            let liquid = |f: &Fluid| types::Liquid {
                id: id_text(f.id.0),
                liquid: types::NewLiquid {
                    kind: liquid_out(&f.kind),
                    outline: all_out(&f.polygon),
                    islands: f.holes.iter().map(|h| all_out(h)).collect(),
                    depth: Some(f.depth),
                    layer: f.layer.map(|l| id_text(l.0)),
                },
            };
            s.fluids.iter().map(liquid).collect()
        })
    }

    fn ground_at(&mut self, at: types::Point) -> Vec<types::Painted> {
        let Ok(at) = point(at) else {
            return Vec::new();
        };
        self.read(|s| {
            let ground = s.surface(Surface::Ground);
            let paints = ground.map_or_else(Vec::new, |g| ground::paints_at(g, at));
            let painted = |(paint, cover)| types::Painted {
                paint: paint_out(paint),
                cover,
            };
            paints.into_iter().map(painted).collect()
        })
    }

    fn portals(&mut self) -> Vec<types::Portal> {
        self.read(|s| {
            let portal = |p: &Portal| {
                let start = p.levels.first().copied();
                types::Portal {
                    id: id_text(p.id.0),
                    portal: types::NewPortal {
                        name: p.label.clone(),
                        start: anchor_out(&p.anchor, start),
                        target: match &p.target {
                            Target::None => types::PortalTarget::Nowhere,
                            Target::Here(a) => {
                                types::PortalTarget::Area(anchor_out(a, a.level.or(start)))
                            }
                            Target::Elsewhere { label, .. } => {
                                types::PortalTarget::OtherMap(label.clone())
                            }
                        },
                        both_ways: p.bidirectional,
                        trigger: trigger_out(p.trigger),
                    },
                }
            };
            s.level_portals().map(portal).collect()
        })
    }

    fn selection(&mut self) -> Vec<types::Id> {
        let Some(work) = &self.work else {
            return Vec::new();
        };
        let element = work.selection.element().map(|e| match e {
            Element::Wall(id) => id.0,
            Element::Door(id) => id.0,
            Element::Light(id) => id.0,
            Element::Note(id) => id.0,
            Element::Path(id) => id.0,
            Element::Fill(id) => id.0,
            Element::Portal(id) => id.0,
        });
        let objects = work.selection.ids().iter().map(|id| id.0);
        objects.chain(element).map(id_text).collect()
    }
}

impl map_edit::Host for State {
    fn add_wall(&mut self, wall: types::NewWall) -> Result<types::Id, String> {
        let points = points(wall.points, 2)?;
        let snaps: Vec<_> = points.into_iter().map(WallSnap::Grid).collect();
        let blocks = Blocking {
            movement: block(wall.blocks.movement),
            sight: block(wall.blocks.sight),
            light: block(wall.blocks.light),
            sound: block(wall.blocks.sound),
        };
        let thick = |t| within("thickness", t, (0.05, limits::MAX_WALL_THICKNESS));
        let look = WallLook {
            style: wall.texture.as_deref().map(hash).transpose()?,
            thickness: wall.thickness.map(thick).transpose()?,
            shadow: wall.shadow,
        };
        self.edit(|e, ids| walls::add_styled_wall(e, ids, &snaps, blocks, look))
            .map(|id| id_text(id.0))
    }

    fn add_door(&mut self, door: types::NewDoor) -> Result<types::Id, String> {
        let wall = WallId(id_of(&door.wall)?);
        let at = point(door.at)?;
        let width = within("width", door.width, (0.05, limits::MAX_DOOR_WIDTH))?;
        let kind = kind_in(door.kind);
        let nearest = self
            .edit(|e, _| {
                let wall = e.scene().wall(wall).ok_or("there is no such wall")?;
                Ok::<_, &str>(nearest_on(wall, at))
            })?
            .ok_or("the wall has no length")?;
        // Another wall may lie on this one: the door goes where it says.
        self.edit(|e, ids| {
            let id = doors::place_door(e, ids, nearest, ON_WALL, width, kind, DoorLook::default())
                .map_err(text)?;
            id.ok_or_else(|| "there is no room for it".to_owned())
        })
        .map(|id| id_text(id.0))
    }

    fn set_door_state(&mut self, door: types::Id, state: types::DoorState) -> Result<(), String> {
        let id = DoorId(id_of(&door)?);
        self.edit(|e, _| doors::edit_door(e, id, |d| d.state = state_in(state)))
    }

    fn add_light(&mut self, light: types::NewLight) -> Result<types::Id, String> {
        let at = point(light.at)?;
        let bright = limits::light_radius(light.bright).map_err(text)?;
        let dim = limits::light_radius(light.dim).map_err(text)?;
        self.edit(|e, ids| {
            let id = LightId(ids.next_id());
            let light = Light {
                bright,
                dim: dim.max(bright),
                color: color_in(light.color),
                levels: vec![e.scene().level.id],
                ..Light::torch(id, at)
            };
            e.execute(&AddLightCommand { light, at: None })?;
            Ok::<_, CommandError>(id_text(id.0))
        })
    }

    fn add_object(&mut self, object: types::NewObject) -> Result<types::Id, String> {
        let asset = hash(&object.asset)?;
        let transform = Transform {
            mirror: object.mirrored,
            ..placed(object.at, object.scale, object.rotation)?
        };
        let known = self.known(&asset);
        let color = object.color.map(color_in);
        let appearance = Appearance {
            mask_color: color.filter(|_| known.as_ref().is_some_and(|a| a.colorable)),
            tint: color.filter(|_| known.as_ref().is_some_and(|a| a.tintable)),
        };
        let named = object.layer.as_deref().map(id_of).transpose()?;
        let target = self.work.as_ref().and_then(|w| w.target_layer);
        self.edit(|e, ids| {
            let layer = named
                .map(LayerId)
                .or(target)
                .or_else(|| e.scene().layers.last().map(|l| l.id))
                .ok_or("the map has no layer")?;
            let id = ObjectId(ids.next_id());
            let object = PlacedObject {
                id,
                layer,
                asset,
                transform,
                appearance,
                clip: None,
                opaque: Opaque::default(),
            };
            e.execute(&PlaceObjectCommand::on_top(object))
                .map_err(text)?;
            Ok::<_, String>(id_text(id.0))
        })
    }

    fn place_object(
        &mut self,
        object: types::Id,
        at: types::Point,
        scale: f64,
        rotation: f64,
    ) -> Result<(), String> {
        let id = ObjectId(id_of(&object)?);
        let to = placed(at, scale, rotation)?;
        self.edit(|e, _| {
            let mirror = e.scene().object(id).is_some_and(|o| o.transform.mirror);
            let transform = Transform { mirror, ..to };
            e.execute(&TransformObjectCommand { id, transform })
        })
    }

    fn add_floor(&mut self, floor: types::NewFloor) -> Result<types::Id, String> {
        let outline = points(floor.outline, 3)?;
        let texture = hash(&floor.texture)?;
        let scale = within("scale", floor.scale, limits::TEXTURE_SCALE)?;
        self.edit(|e, ids| fills::add_fill(e, ids, texture, outline, scale, None))
            .map(|id| id_text(id.0))
    }

    fn add_path(&mut self, path: types::NewPath) -> Result<types::Id, String> {
        let points = points(path.points, 2)?;
        let texture = hash(&path.texture)?;
        let width = within("width", path.width, (0.05, limits::MAX_PATH_WIDTH))?;
        self.edit(|e, ids| paths::add_path(e, ids, points, width, texture, None))
            .map(|id| id_text(id.0))
    }

    fn add_note(&mut self, note: types::NewNote) -> Result<types::Id, String> {
        let at = point(note.at)?;
        let (title, gm_notes) = (short("title", note.title)?, short("text", note.text)?);
        self.edit(|e, ids| {
            let id = notes::place_note(e, ids, at)?;
            notes::edit_note(e, id, |n| {
                n.title = title;
                n.gm_notes = gm_notes;
            })?;
            Ok::<_, CommandError>(id_text(id.0))
        })
    }

    fn add_liquid(&mut self, liquid: types::NewLiquid) -> Result<types::Id, String> {
        let kind = liquid_in(liquid.kind)?;
        let polygon = points(liquid.outline, 3)?;
        let holes: Vec<_> = liquid
            .islands
            .into_iter()
            .map(|island| points(island, 3))
            .collect::<Result<_, _>>()?;
        if polygon.len() + holes.iter().map(Vec::len).sum::<usize>() > limits::MAX_POINTS {
            return Err("it has too many points".into());
        }
        let deep = |d| within("depth", d, (0.0, limits::MAX_DEPTH));
        let depth = liquid.depth.map(deep).transpose()?;
        let layer = liquid.layer.as_deref().map(id_of).transpose()?;
        self.edit(|e, ids| {
            let id = FluidId(ids.next_id());
            let fluid = Fluid {
                id,
                layer: layer.map(LayerId),
                gameplay: kind.default_gameplay(),
                kind,
                polygon,
                holes,
                depth: depth.unwrap_or(fluids::DEFAULT_DEPTH),
                flow: None,
                opaque: Opaque::default(),
            };
            fluids::add(e, fluid).map(|()| id_text(id.0))
        })
    }

    fn paint_ground(&mut self, stroke: types::GroundStroke) -> Result<(), String> {
        let points = points(stroke.points, 1)?;
        let radius = within("radius", stroke.radius, limits::BRUSH_RADIUS)?;
        let softness = within("softness", stroke.softness, (0.0, 1.0))?;
        self.paint(stroke.cover, stroke.paint, |scene| {
            ground::Cover::stroke(scene, &points, radius, softness)
                .ok_or("the stroke is too long; make several")
        })
    }

    fn cover_ground(&mut self, area: types::GroundArea) -> Result<(), String> {
        let outline = points(area.outline, 3)?;
        let edge = within("edge", area.edge, (0.0, limits::BRUSH_RADIUS.1))?;
        self.paint(area.cover, area.paint, |scene| {
            Ok(ground::Cover::area(scene, &outline, edge))
        })
    }

    fn add_portal(&mut self, portal: types::NewPortal) -> Result<types::Id, String> {
        let label = short("name", portal.name)?;
        let id = PortalId(self.outside.ids.next_id());
        let (start, from) = anchor_in(portal.start, AnchorId(self.outside.ids.next_id()))?;
        let target = match portal.target {
            types::PortalTarget::Nowhere => None,
            types::PortalTarget::Area(area) => {
                Some(anchor_in(area, AnchorId(self.outside.ids.next_id()))?)
            }
            types::PortalTarget::OtherMap(_) => {
                return Err("only the user can link to another map".into());
            }
        };
        self.edit(|e, _| {
            let here = e.scene().level.id;
            let (from, to) = (
                from.unwrap_or(here),
                target.as_ref().and_then(|t| t.1).unwrap_or(here),
            );
            let levels = e.scene().levels();
            if [from, to]
                .iter()
                .any(|l| !levels.iter().any(|i| i.id == *l))
            {
                return Err("there is no such level".to_owned());
            }
            let portal = Portal {
                id,
                label,
                anchor: start,
                target: target.map_or(Target::None, |(anchor, _)| {
                    Target::Here(Anchor {
                        level: (to != from).then_some(to),
                        ..anchor
                    })
                }),
                bidirectional: portal.both_ways,
                trigger: trigger_in(portal.trigger),
                elevation_change: 0.0,
                active: true,
                levels: vec![from],
                opaque: Opaque::default(),
            };
            e.execute(&AddPortalCommand { portal, at: None })
                .map_err(text)?;
            Ok(id_text(id.0))
        })
    }

    fn remove(&mut self, element: types::Id) -> Result<(), String> {
        let id = id_of(&element)?;
        self.edit(|e, _| {
            let s = e.scene();
            if s.wall(WallId(id)).is_some() {
                walls::remove_wall(e, WallId(id))
            } else if s.door(DoorId(id)).is_some() {
                doors::remove_door(e, DoorId(id))
            } else if s.light(LightId(id)).is_some() {
                lights::remove_light(e, LightId(id))
            } else if s.note(NoteId(id)).is_some() {
                notes::remove_note(e, NoteId(id))
            } else if s.path(PathId(id)).is_some() {
                paths::remove_path(e, PathId(id))
            } else if s.fill(FillId(id)).is_some() {
                fills::remove_fill(e, FillId(id))
            } else if s.portal(PortalId(id)).is_some() {
                portals::remove_portal(e, PortalId(id))
            } else if s.fluids.iter().any(|f| f.id == FluidId(id)) {
                fluids::remove(e, FluidId(id))
            } else {
                e.execute(&RemoveObjectCommand { id: ObjectId(id) })
            }
        })
    }

    fn resize(&mut self, size: types::Point) -> Result<(), String> {
        let side = |what, v| within(what, v, (1.0, MAX_MAP_CELLS)).map(f64::round);
        let size = geometry::Point::new(side("width", size.x)?, side("height", size.y)?);
        self.edit(|e, _| {
            e.execute(&ResizeMapCommand {
                size,
                offset: geometry::Point::new(0.0, 0.0),
                restore: None,
            })
        })
    }
}

/// How far from the wall a door's place may be after rounding.
const ON_WALL: f64 = 1e-6;

const NO_MAP: &str = "there is no map right now";

/// An angle as 0 to 360 degrees.
fn degrees(angle: f64) -> Result<f64, String> {
    if !angle.is_finite() {
        return Err("the rotation is no number".into());
    }
    Ok(angle.rem_euclid(360.0))
}

fn placed(at: types::Point, scale: f64, rotation: f64) -> Result<Transform, String> {
    let scale = within("scale", scale, limits::OBJECT_SCALE)?;
    Ok(Transform {
        rotation: degrees(rotation)?,
        scale: geometry::Point::new(scale, scale),
        ..Transform::at(point(at)?)
    })
}

/// The point of `wall` nearest to `p`.
fn nearest_on(wall: &Wall, p: geometry::Point) -> Option<geometry::Point> {
    wall.segments()
        .map(|(a, b)| closest_on_segment(p, a, b))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(nearest, _)| nearest)
}

/// The grid's unit, as shown behind lengths.
pub fn unit(scene: &Scene) -> String {
    match &scene.grid.unit {
        DistanceUnit::Feet => "ft".into(),
        DistanceUnit::Meters => "m".into(),
        DistanceUnit::Other(u) => u.clone(),
    }
}

impl State {
    /// Looks something up in the asset library, opened when first needed.
    fn library<R>(&mut self, look: impl FnOnce(&dyn AssetLibrary) -> R) -> Option<R> {
        if self.library.is_none() {
            self.library = (self.outside.open_library)()
                .inspect_err(|e| self.log.write(&format!("Asset library: {e}")))
                .ok();
        }
        self.library.as_ref().map(|l| look(l.as_ref()))
    }

    fn known(&mut self, asset: &ContentHash) -> Option<AssetSummary> {
        self.library(|l| l.asset(asset).ok().flatten()).flatten()
    }
}

impl assets::Host for State {
    fn search(
        &mut self,
        words: String,
        category: Option<String>,
        limit: u32,
    ) -> Vec<assets::Found> {
        let query = AssetQuery {
            text: words,
            category,
            limit: limit.min(LARGEST_SEARCH) as usize,
            ..AssetQuery::default()
        };
        let found = |a: AssetSummary| assets::Found {
            asset: a.hash.as_str().into(),
            name: a.name,
            category: a.category,
            size: types::Point {
                x: f64::from(a.width) / ASSET_PIXELS_PER_CELL,
                y: f64::from(a.height) / ASSET_PIXELS_PER_CELL,
            },
            colorable: a.colorable || a.tintable,
        };
        let assets = self.library(|l| l.search(&query).unwrap_or_default());
        assets.unwrap_or_default().into_iter().map(found).collect()
    }

    fn picked(&mut self) -> Option<types::Asset> {
        let work = self.work.as_ref()?;
        work.picked.as_ref().map(|h| h.as_str().into())
    }
}
