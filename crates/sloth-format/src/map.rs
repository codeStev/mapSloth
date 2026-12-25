//! DTOs of `map.json`. Fields the DTOs don't name are kept in `extra` and
//! written back unchanged; walls, doors, lights etc. live there until their
//! milestone gives them typed fields.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Unknown fields of a JSON object, in their original order.
pub type Extra = Map<String, Value>;

/// The manifest of a `.slothmap` file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MapDocument {
    /// Semantic version of the schema, e.g. `1.0.0`.
    pub schema_version: String,
    /// Stable map id (UUID).
    pub id: String,
    /// Display name.
    pub name: String,
    /// Grid geometry and scale.
    pub grid: GridDto,
    /// Map size in grid units.
    pub bounds: BoundsDto,
    /// Layers in draw order.
    #[serde(default)]
    pub layers: Vec<LayerDto>,
    /// Placed assets in draw order.
    #[serde(default)]
    pub objects: Vec<ObjectDto>,
    /// Walls (VTT movement and line of sight).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub walls: Vec<WallDto>,
    /// Doors and windows in wall segments.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub doors: Vec<DoorDto>,
    /// Light sources.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lights: Vec<LightDto>,
    /// Keyed notes (always written, like the spec's examples).
    #[serde(default)]
    pub notes: Vec<NoteDto>,
    /// Fluid areas (always written, like the spec's examples).
    #[serde(default)]
    pub fluids: Vec<FluidDto>,
    /// Portals (always written, like the spec's examples).
    #[serde(default)]
    pub portals: Vec<PortalDto>,
    /// Paths (roads, trails) in draw order (ADR-0030).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<PathDto>,
    /// Levels with their art (ADR-0032); absent for maps with one level,
    /// whose art is at the top level.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub levels: Vec<LevelDto>,
    /// Id of the level the map was saved on (with `levels` only): it opens
    /// there. Absent: on the ground level (ADR-0088).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_level: Option<String>,
    /// Painted terrain (ADR-0028).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terrain: Option<TerrainDto>,
    /// Floor fills in draw order (ADR-0026).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fills: Vec<FillDto>,
    /// Everything else: `assetRefs`, `walls`, `doors`, `lights`, `extensions`, …
    #[serde(flatten)]
    pub extra: Extra,
}

/// `grid`: type, real-world cell size and unit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GridDto {
    /// `square`, `hex-row`, `hex-col` or `none`.
    #[serde(rename = "type")]
    pub kind: String,
    /// Real-world size of one cell.
    pub cell_size: f64,
    /// Unit of `cell_size`, e.g. `ft`.
    pub unit: String,
    /// Other fields (e.g. `origin`).
    #[serde(flatten)]
    pub extra: Extra,
}

/// `bounds`: width and height in grid units.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoundsDto {
    /// Width in grid units.
    pub width: f64,
    /// Height in grid units.
    pub height: f64,
    /// Other fields.
    #[serde(flatten)]
    pub extra: Extra,
}

/// One entry of `layers`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayerDto {
    /// Stable id (UUID).
    pub id: String,
    /// Display name.
    pub name: String,
    /// `raster`, `vector`, `objects`, `overhead` or `gm`.
    pub kind: String,
    /// Shown in editor and exports.
    #[serde(default = "yes")]
    pub visible: bool,
    /// 0.0 to 1.0.
    #[serde(default = "one")]
    pub opacity: f64,
    /// Paint sheets on the layer (ADR-0056).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paints: Vec<PaintDto>,
    /// Whether its objects go to VTTs as tiles of their own instead of into
    /// the image; absent: only on `gm` layers (ADR-0084).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tiles: Option<bool>,
    /// What is on it can't be picked or changed in the editor (ADR-0122).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    /// Other fields (e.g. `elevation`, `blend`).
    #[serde(flatten)]
    pub extra: Extra,
}

/// A paint sheet in a layer's `paints`: a splat map like `terrain`,
/// transparent where nothing is painted, drawn above the layer's fills and
/// right above object `above` in the layer's order (none: under them all).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaintDto {
    /// Stable id (UUID).
    pub id: String,
    /// Id of the object it lies on; absent: under all the layer's objects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub above: Option<String>,
    /// Slots and weights, as in `terrain`.
    pub terrain: TerrainDto,
    /// Other fields.
    #[serde(flatten)]
    pub extra: Extra,
}

/// One entry of `objects`: a placed asset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ObjectDto {
    /// Stable id (UUID).
    pub id: String,
    /// Id of the layer it's on.
    pub layer: String,
    /// Content hash `sha256-<hex>`.
    pub asset: String,
    /// Center in grid units.
    pub pos: [f64; 2],
    /// Clockwise rotation in degrees.
    #[serde(default)]
    pub rotation: f64,
    /// Scale factors.
    #[serde(default = "unit_scale")]
    pub scale: [f64; 2],
    /// Mirrored horizontally.
    #[serde(default)]
    pub mirror: bool,
    /// The part of the asset shown (a broken piece): a polygon in the asset
    /// image's coordinates (0..1, x right, y down); absent = all of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clip: Option<Vec<[f64; 2]>>,
    /// Other fields (e.g. `tint`, `colorMask`).
    #[serde(flatten)]
    pub extra: Extra,
}

/// One entry of `walls`: a polyline with blocking values.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WallDto {
    /// Stable id (UUID).
    pub id: String,
    /// Vertices in grid units.
    pub points: Vec<[f64; 2]>,
    /// What the wall blocks.
    #[serde(default)]
    pub blocks: BlocksDto,
    /// Ids of the levels it is on (absent = every level).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub levels: Vec<String>,
    /// Content hash of the wall texture it is drawn with (absent: not drawn).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    /// How thick it is drawn, in grid units (absent: as thick as its
    /// texture is high).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness: Option<f64>,
    /// Whether it casts a soft shadow where it is drawn (absent: no).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shadow: bool,
    /// Other fields (e.g. `oneWay`, `height`).
    #[serde(flatten)]
    pub extra: Extra,
}

/// One entry of `notes`: a keyed note.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteDto {
    /// Stable id (UUID).
    pub id: String,
    /// Label on the map, e.g. `12`.
    #[serde(default)]
    pub key: String,
    /// Marker position in grid units.
    pub pos: [f64; 2],
    /// Title.
    #[serde(default)]
    pub title: String,
    /// Read-aloud text (Markdown).
    #[serde(default)]
    pub read_aloud: String,
    /// GM notes (Markdown).
    #[serde(default)]
    pub gm_notes: String,
    /// Ids of the levels it is on (absent = every level).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub levels: Vec<String>,
    /// Other fields (e.g. `region`, `handouts`, `links`).
    #[serde(flatten)]
    pub extra: Extra,
}

/// One entry of `lights`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LightDto {
    /// Stable id (UUID).
    pub id: String,
    /// Center in grid units.
    pub pos: [f64; 2],
    /// Bright radius in grid units.
    #[serde(default)]
    pub bright: f64,
    /// Dim radius in grid units.
    #[serde(default)]
    pub dim: f64,
    /// `#rrggbb`.
    #[serde(default = "white")]
    pub color: String,
    /// 0.0 to 1.0.
    #[serde(default = "one")]
    pub intensity: f64,
    /// Beam width in degrees (absent = 360, all around).
    #[serde(default = "full_circle")]
    pub angle: f64,
    /// Where the beam points, degrees clockwise from straight down (absent = 0).
    #[serde(default)]
    pub rotation: f64,
    /// `on` or `off`.
    #[serde(default = "on")]
    pub state: String,
    /// Ids of the levels it is on (absent = every level).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub levels: Vec<String>,
    /// Other fields (e.g. `animation`, `elevation`).
    #[serde(flatten)]
    pub extra: Extra,
}

fn full_circle() -> f64 {
    360.0
}

fn white() -> String {
    "#ffffff".into()
}

fn on() -> String {
    "on".into()
}

/// One entry of `doors`: a span of a wall segment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DoorDto {
    /// Stable id (UUID).
    pub id: String,
    /// Id of the wall it sits in.
    pub wall: String,
    /// Index of the wall segment.
    pub segment: usize,
    /// Start and end as fractions along the segment.
    pub span: [f64; 2],
    /// `door`, `secret`, `window`, `portcullis` or `gate`.
    #[serde(rename = "type", default = "door")]
    pub kind: String,
    /// `closed`, `open`, `locked` or `jammed`.
    #[serde(default = "closed")]
    pub state: String,
    /// Other fields (e.g. `blocksWhen`, `swing`, `lock`, `assets`, `sounds`).
    #[serde(flatten)]
    pub extra: Extra,
}

fn door() -> String {
    "door".into()
}

fn closed() -> String {
    "closed".into()
}

/// `blocks` of a wall: `none`, `limited` or `full` per sense.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BlocksDto {
    /// Movement.
    #[serde(rename = "move", default = "full")]
    pub movement: String,
    /// Sight.
    #[serde(default = "full")]
    pub sight: String,
    /// Light.
    #[serde(default = "full")]
    pub light: String,
    /// Sound.
    #[serde(default = "full")]
    pub sound: String,
    /// Other fields.
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for BlocksDto {
    fn default() -> Self {
        Self {
            movement: full(),
            sight: full(),
            light: full(),
            sound: full(),
            extra: Extra::new(),
        }
    }
}

fn full() -> String {
    "full".into()
}

/// One entry of `fluids`: an area of liquid with holes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FluidDto {
    /// Stable id (UUID).
    pub id: String,
    /// The layer it is on (id); absent: the ground, above the leading
    /// `raster` layers (ADR-0123).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    /// Outline in grid units.
    pub polygon: Vec<[f64; 2]>,
    /// Islands inside the outline.
    #[serde(default)]
    pub holes: Vec<Vec<[f64; 2]>>,
    /// `water`, `lava`, `swamp`, `acid`, `custom` or another name.
    #[serde(rename = "type")]
    pub kind: String,
    /// Depth in the grid's unit.
    #[serde(default)]
    pub depth: f64,
    /// Flow, or `null`.
    #[serde(default)]
    pub flow: Option<FlowDto>,
    /// Gameplay tags.
    #[serde(default)]
    pub gameplay: Vec<String>,
    /// Other fields (e.g. `style`, `level`).
    #[serde(flatten)]
    pub extra: Extra,
}

/// `flow` of a fluid.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlowDto {
    /// Direction.
    pub dir: [f64; 2],
    /// Speed in grid units per second.
    pub speed: f64,
    /// Other fields.
    #[serde(flatten)]
    pub extra: Extra,
}

/// One entry of `portals`: from anchor `a` to `b`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortalDto {
    /// Stable id (UUID).
    pub id: String,
    /// Where it starts.
    pub a: PortalEndDto,
    /// Where it leads (absent while unlinked).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub b: Option<PortalEndDto>,
    /// Works both ways.
    #[serde(default = "yes")]
    pub bidirectional: bool,
    /// `enter`, `interact` or `gm`.
    #[serde(default = "enter")]
    pub trigger: String,
    /// Elevation change in the grid's unit.
    #[serde(default)]
    pub elevation_change: f64,
    /// `active` or `dormant`.
    #[serde(default = "active")]
    pub state: String,
    /// Ids of the levels it is on (absent = every level).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub levels: Vec<String>,
    /// Other fields (e.g. `transmits`, `condition`, `label`).
    #[serde(flatten)]
    pub extra: Extra,
}

/// One end of a portal: an area on this map (`scene: "self"`, `shape`) or
/// an anchor in another map (`scene: <map id>`, `anchor`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortalEndDto {
    /// Anchor id (UUID) of an area on this map.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// `self` or the other map's id.
    #[serde(default = "this_scene")]
    pub scene: String,
    /// The area: `{ "rect": [x, y, w, h] }`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<Value>,
    /// Facing after arrival, in degrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facing: Option<f64>,
    /// The level the area is on, if not the portal's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<String>,
    /// The anchor id in the other map.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<String>,
    /// Other fields (e.g. `file`, `label`).
    #[serde(flatten)]
    pub extra: Extra,
}

fn enter() -> String {
    "enter".into()
}

fn active() -> String {
    "active".into()
}

fn this_scene() -> String {
    "self".into()
}

/// One entry of `levels`: a floor with its own art.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LevelDto {
    /// Stable id (UUID); walls, lights, notes and portals refer to it.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Elevation of its floor, in the grid's unit.
    #[serde(default)]
    pub elevation: f64,
    /// Height up to the next floor, in the grid's unit.
    #[serde(default = "ten")]
    pub height: f64,
    /// Layers in draw order.
    #[serde(default)]
    pub layers: Vec<LayerDto>,
    /// Placed assets in draw order.
    #[serde(default)]
    pub objects: Vec<ObjectDto>,
    /// Floor fills.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fills: Vec<FillDto>,
    /// Painted terrain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terrain: Option<TerrainDto>,
    /// Liquids.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fluids: Vec<FluidDto>,
    /// Paths.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<PathDto>,
    /// Other fields.
    #[serde(flatten)]
    pub extra: Extra,
}

fn ten() -> f64 {
    10.0
}

/// One entry of `paths`: a textured strip along a line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PathDto {
    /// Stable id (UUID).
    pub id: String,
    /// The layer it is on (id); absent: the ground, above the leading
    /// `raster` layers (ADR-0123).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    /// Control points in grid units.
    pub points: Vec<[f64; 2]>,
    /// Width in grid units.
    pub width: f64,
    /// Content hash of the texture running along the path.
    pub texture: String,
    /// Closed loop.
    #[serde(default)]
    pub closed: bool,
    /// Smooth curve through the points.
    #[serde(default = "yes")]
    pub smooth: bool,
    /// Soft edge width as a fraction of the half width.
    #[serde(default = "default_fade")]
    pub fade: f64,
    /// Other fields.
    #[serde(flatten)]
    pub extra: Extra,
}

fn default_fade() -> f64 {
    0.3
}

/// `terrain`: texture slots and a weight map over the whole map.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerrainDto {
    /// Content hash per slot, `null` = unused.
    pub slots: Vec<Option<String>>,
    /// Texture scale per slot.
    #[serde(default)]
    pub scales: Vec<f64>,
    /// Plain colour per slot (`#rrggbb`, or null), painted where the slot
    /// has no texture; absent if no slot has one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub colors: Vec<Option<String>>,
    /// Weight samples per grid cell along each axis.
    pub samples_per_cell: u32,
    /// Samples along x.
    pub width: u32,
    /// Samples along y.
    pub height: u32,
    /// Base64 of the row-major weights, one byte per slot per sample.
    pub weights: String,
    /// Other fields.
    #[serde(flatten)]
    pub extra: Extra,
}

/// One entry of `fills`: a polygon on a raster layer covered with a
/// repeating texture.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FillDto {
    /// Stable id (UUID).
    pub id: String,
    /// Id of the raster layer it's on.
    pub layer: String,
    /// Outline in grid units, closed implicitly.
    pub polygon: Vec<[f64; 2]>,
    /// Content hash `sha256-<hex>` of the tileable texture.
    pub texture: String,
    /// Texture scale; 1.0 repeats it at its native size (256 px per cell).
    #[serde(default = "one")]
    pub scale: f64,
    /// How far the texture is turned, in degrees clockwise (ADR-0124).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rotation: f64,
    /// How much darker it is drawn, 0 to 1 (ADR-0124).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub shade: f64,
    /// Color multiplied onto the texture, `#rrggbb[aa]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tint: Option<String>,
    /// Other fields (e.g. `holes`).
    #[serde(flatten)]
    pub extra: Extra,
}

fn yes() -> bool {
    true
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

fn one() -> f64 {
    1.0
}

fn unit_scale() -> [f64; 2] {
    [1.0, 1.0]
}
