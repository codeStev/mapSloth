//! The scene (a map): grid, layers and placed objects.

use crate::{
    color::Appearance,
    door::Door,
    fill::Fill,
    fluid::Fluid,
    geometry::{Point, Transform},
    id::{
        AnchorId, DoorId, FillId, LayerId, LightId, NoteId, ObjectId, PathId, PortalId, SceneId,
        WallId,
    },
    level::{Level, LevelInfo, on_level},
    light::Light,
    note::Note,
    opaque::Opaque,
    path::Path,
    portal::{Portal, Target},
    terrain::Terrain,
    wall::Wall,
};

/// Grid geometry and real-world scale.
#[derive(Debug, Clone, PartialEq)]
pub struct Grid {
    /// Cell shape.
    pub kind: GridKind,
    /// Real-world size of one cell, e.g. 5.0 (see `unit`).
    pub cell_size: f64,
    /// Real-world unit of `cell_size`.
    pub unit: DistanceUnit,
}

/// Cell shape of the grid. Hex grids are stored now; editing support follows after the MVP.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GridKind {
    /// Square cells.
    Square,
    /// Hexagons in rows (pointy top).
    HexRow,
    /// Hexagons in columns (flat top).
    HexColumn,
    /// No grid.
    None,
}

/// Unit of the grid's real-world scale.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DistanceUnit {
    /// Feet.
    Feet,
    /// Meters.
    Meters,
    /// Any other unit, e.g. miles on a world map.
    Other(String),
}

impl Default for Grid {
    fn default() -> Self {
        Self {
            kind: GridKind::Square,
            cell_size: 5.0,
            unit: DistanceUnit::Feet,
        }
    }
}

/// What a layer holds and how it is drawn relative to tokens in a VTT.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerKind {
    /// Painted ground (floors, terrain).
    Raster,
    /// Vector shapes (paths, areas).
    Vector,
    /// Placed objects below tokens.
    Objects,
    /// Placed objects drawn above tokens (roofs, canopies).
    Overhead,
    /// Visible to the game master only.
    Gm,
}

impl LayerKind {
    /// Whether objects can be placed on this kind of layer.
    pub fn holds_objects(self) -> bool {
        !matches!(self, LayerKind::Raster | LayerKind::Vector)
    }
}

/// A layer of the scene. The scene's layer order is the draw order.
#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    /// Stable id.
    pub id: LayerId,
    /// Display name.
    pub name: String,
    /// What the layer holds.
    pub kind: LayerKind,
    /// Shown in the editor and exports.
    pub visible: bool,
    /// 0.0 (transparent) to 1.0 (opaque).
    pub opacity: f64,
    /// File content not modeled by the domain.
    pub opaque: Opaque,
}

impl Layer {
    /// A visible, opaque layer.
    pub fn new(id: LayerId, name: impl Into<String>, kind: LayerKind) -> Self {
        Self {
            id,
            name: name.into(),
            kind,
            visible: true,
            opacity: 1.0,
            opaque: Opaque::default(),
        }
    }
}

/// Content hash of an asset (`sha256-<hex>`), the only way objects refer to
/// assets (ADR-0008, ADR-0009).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ContentHash(String);

impl ContentHash {
    /// Accepts `sha256-` followed by 64 lowercase hex digits.
    pub fn parse(value: &str) -> Option<Self> {
        let hex = value.strip_prefix("sha256-")?;
        let valid = hex.len() == 64
            && hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        valid.then(|| Self(value.to_string()))
    }

    /// The full `sha256-<hex>` string.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Size of an object at scale 1, in grid units, until asset metadata provides
/// real sizes (M2 asset store). Shared by hit-testing and rendering.
pub const PLACEHOLDER_SIZE: Point = Point::new(1.0, 1.0);

/// An asset placed on an object layer.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedObject {
    /// Stable id.
    pub id: ObjectId,
    /// Layer the object lives on.
    pub layer: LayerId,
    /// The asset's content hash.
    pub asset: ContentHash,
    /// Placement.
    pub transform: Transform,
    /// Tint and recolor.
    pub appearance: Appearance,
    /// File content not modeled by the domain.
    pub opaque: Opaque,
}

/// A map: grid, size, layers and placed objects. Changed only through
/// commands (ADR-0006).
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    /// Stable id.
    pub id: SceneId,
    /// Display name.
    pub name: String,
    /// Grid geometry.
    pub grid: Grid,
    /// Width and height in grid units.
    pub size: Point,
    /// Layers in draw order (first = bottom).
    pub layers: Vec<Layer>,
    /// Objects in draw order within the scene (first = bottom).
    pub objects: Vec<PlacedObject>,
    /// Floor fills in draw order (first = bottom), drawn below all objects.
    pub fills: Vec<Fill>,
    /// Walls (VTT line of sight and movement).
    pub walls: Vec<Wall>,
    /// Doors and windows in wall segments.
    pub doors: Vec<Door>,
    /// Light sources.
    pub lights: Vec<Light>,
    /// Keyed notes.
    pub notes: Vec<Note>,
    /// Fluid areas (water, lava, …), drawn above terrain and fills.
    pub fluids: Vec<Fluid>,
    /// Paths (roads, trails), drawn above fills and below liquids.
    pub paths: Vec<Path>,
    /// Portals (stairs, teleporters, links to other maps).
    pub portals: Vec<Portal>,
    /// Painted terrain below fills and objects (`None` = not painted).
    pub terrain: Option<Terrain>,
    /// How dark the map is without its lights: 0 = daylight, 1 = night
    /// (spec `ambient.darkness`; VTTs only show lights in the dark).
    pub darkness: f64,
    /// The current level (its art is in the fields above).
    pub level: LevelInfo,
    /// The other levels with their art.
    pub other_levels: Vec<Level>,
    /// Position of the current level among all levels (bottom first).
    pub level_index: usize,
    /// File content of the current level not modeled by the domain.
    pub level_opaque: Opaque,
    /// File content not modeled by the domain yet (walls, lights, notes, …).
    pub opaque: Opaque,
}

impl Scene {
    /// An empty scene with the given layers.
    pub fn new(
        id: SceneId,
        name: impl Into<String>,
        grid: Grid,
        size: Point,
        layers: Vec<Layer>,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            grid,
            size,
            layers,
            objects: Vec::new(),
            fills: Vec::new(),
            walls: Vec::new(),
            doors: Vec::new(),
            lights: Vec::new(),
            notes: Vec::new(),
            fluids: Vec::new(),
            paths: Vec::new(),
            portals: Vec::new(),
            terrain: None,
            darkness: 0.0,
            level: LevelInfo::ground(),
            other_levels: Vec::new(),
            level_index: 0,
            level_opaque: Opaque::default(),
            opaque: Opaque::default(),
        }
    }

    /// The layer with `id`, if any.
    pub fn layer(&self, id: LayerId) -> Option<&Layer> {
        self.layers.iter().find(|l| l.id == id)
    }

    /// Objects on visible layers, bottom to top: layers in order, objects
    /// in draw order within their layer. This is what's drawn and hit.
    pub fn visible_objects(&self) -> impl Iterator<Item = &PlacedObject> {
        self.layers
            .iter()
            .filter(|l| l.visible)
            .flat_map(move |l| self.objects.iter().filter(move |o| o.layer == l.id))
    }

    /// Fills on visible layers, bottom to top (layers in order).
    pub fn visible_fills(&self) -> impl Iterator<Item = &Fill> {
        self.layers
            .iter()
            .filter(|l| l.visible)
            .flat_map(move |l| self.fills.iter().filter(move |f| f.layer == l.id))
    }

    /// The wall with `id`, if any.
    pub fn wall(&self, id: WallId) -> Option<&Wall> {
        self.walls.iter().find(|w| w.id == id)
    }

    /// Walls on the current level.
    pub fn level_walls(&self) -> impl DoubleEndedIterator<Item = &Wall> {
        let level = self.level.id;
        self.walls
            .iter()
            .filter(move |w| on_level(&w.levels, level))
    }

    /// Doors in walls on the current level.
    pub fn level_doors(&self) -> impl DoubleEndedIterator<Item = &Door> {
        let level = self.level.id;
        self.doors.iter().filter(move |d| {
            self.wall(d.wall)
                .is_some_and(|w| on_level(&w.levels, level))
        })
    }

    /// Lights on the current level.
    pub fn level_lights(&self) -> impl DoubleEndedIterator<Item = &Light> {
        let level = self.level.id;
        self.lights
            .iter()
            .filter(move |l| on_level(&l.levels, level))
    }

    /// Notes on the current level.
    pub fn level_notes(&self) -> impl DoubleEndedIterator<Item = &Note> {
        let level = self.level.id;
        self.notes
            .iter()
            .filter(move |n| on_level(&n.levels, level))
    }

    /// Portals on the current level.
    pub fn level_portals(&self) -> impl DoubleEndedIterator<Item = &Portal> {
        let level = self.level.id;
        self.portals.iter().filter(move |p| p.shows_on(level))
    }

    /// All levels' names and heights, bottom first.
    pub fn levels(&self) -> Vec<&LevelInfo> {
        let mut all: Vec<&LevelInfo> = self.other_levels.iter().map(|l| &l.info).collect();
        all.insert(self.level_index.min(all.len()), &self.level);
        all
    }

    /// Moves the current level's art out (leaving the art fields empty).
    pub fn take_current_level(&mut self) -> Level {
        Level {
            info: self.level.clone(),
            layers: std::mem::take(&mut self.layers),
            objects: std::mem::take(&mut self.objects),
            fills: std::mem::take(&mut self.fills),
            terrain: self.terrain.take(),
            fluids: std::mem::take(&mut self.fluids),
            paths: std::mem::take(&mut self.paths),
            opaque: std::mem::take(&mut self.level_opaque),
        }
    }

    /// Makes `level` the current one (its art goes into the art fields).
    pub fn put_current_level(&mut self, level: Level) {
        self.level = level.info;
        self.layers = level.layers;
        self.objects = level.objects;
        self.fills = level.fills;
        self.terrain = level.terrain;
        self.fluids = level.fluids;
        self.paths = level.paths;
        self.level_opaque = level.opaque;
    }

    /// The portal with `id`, if any.
    pub fn portal(&self, id: PortalId) -> Option<&Portal> {
        self.portals.iter().find(|p| p.id == id)
    }

    /// The portal with an anchor `id` (its start or a same-map target).
    pub fn portal_with_anchor(&self, id: AnchorId) -> Option<&Portal> {
        self.portals
            .iter()
            .find(|p| p.anchor.id == id || matches!(&p.target, Target::Here(a) if a.id == id))
    }

    /// The path with `id`, if any.
    pub fn path(&self, id: PathId) -> Option<&Path> {
        self.paths.iter().find(|p| p.id == id)
    }

    /// The note with `id`, if any.
    pub fn note(&self, id: NoteId) -> Option<&Note> {
        self.notes.iter().find(|n| n.id == id)
    }

    /// The light with `id`, if any.
    pub fn light(&self, id: LightId) -> Option<&Light> {
        self.lights.iter().find(|l| l.id == id)
    }

    /// The door with `id`, if any.
    pub fn door(&self, id: DoorId) -> Option<&Door> {
        self.doors.iter().find(|d| d.id == id)
    }

    /// The fill with `id`, if any.
    pub fn fill(&self, id: FillId) -> Option<&Fill> {
        self.fills.iter().find(|f| f.id == id)
    }

    /// The object with `id`, if any.
    pub fn object(&self, id: ObjectId) -> Option<&PlacedObject> {
        self.objects.iter().find(|o| o.id == id)
    }

    /// Position of object `id` in draw order.
    pub fn object_index(&self, id: ObjectId) -> Option<usize> {
        self.objects.iter().position(|o| o.id == id)
    }
}
