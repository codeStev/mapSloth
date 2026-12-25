//! Parameters of the tools for levels, ground, notes, portals and editing
//! elements (the first tools' parameters live next to them in `tools.rs`).

use rmcp::schemars;
use serde::Deserialize;

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddLevel {
    /// The new level's name.
    pub name: String,
    /// Add it below the current level (a cellar) instead of above; default false.
    pub below: Option<bool>,
    /// Switch to it afterwards; default true.
    pub switch_to: Option<bool>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SwitchLevel {
    /// The level's name (as get_map lists it).
    pub name: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddFill {
    /// A floor texture's hash (search_assets, e.g. category "tilesets" or "terrain").
    pub texture: String,
    /// The area as a polygon in cells, [[x, y], …]; or use `rect`.
    pub polygon: Option<Vec<[f64; 2]>>,
    /// The area as [x, y, width, height] in cells.
    pub rect: Option<[f64; 4]>,
    /// Texture scale; default 1.
    pub scale: Option<f64>,
    /// Turns the texture (not the outline), degrees clockwise; default 0.
    pub rotation: Option<f64>,
    /// Tint for grey textures, "#rrggbb".
    pub color: Option<String>,
    /// The layer (by name); default the first floor layer. Fills on upper
    /// layers cover objects below them (e.g. roofs).
    pub layer: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DrawPath {
    /// The path texture's hash (search_assets, e.g. category "paths").
    pub texture: String,
    /// Points along the path in cells, at least two; it is drawn smooth.
    pub points: Vec<[f64; 2]>,
    /// Width in cells; default 1.5.
    pub width: Option<f64>,
    /// The layer (by name) to put it on: above its floors, under its
    /// objects; default "ground", above the Floor layers at the bottom.
    pub layer: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetTerrainSlot {
    /// Slot number from 1 (the base that covers the map); one past the
    /// last adds a slot (up to 32).
    pub slot: usize,
    /// A terrain texture's hash to put there (any asset works; see-through
    /// parts show slot 1).
    pub texture: Option<String>,
    /// Or a plain colour "#rrggbb" to paint with instead of a texture.
    pub color: Option<String>,
    /// Remove the slot instead (on the ground what was painted with it goes
    /// to the base, on a layer it disappears).
    pub remove: Option<bool>,
    /// Paint on a sheet on this layer (by name) instead of the ground
    /// terrain: over the layer's floors and the layers below, under all its
    /// objects (or see `above`); transparent where nothing is painted.
    pub layer: Option<String>,
    /// With a layer (or alone, then on the object's layer): the sheet
    /// right above this object (an id from list_objects): over it and what
    /// is below it, under the objects above it. Made on first use.
    pub above: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PaintTerrain {
    /// Slot to paint towards, from 1 (get_map lists the slots).
    pub slot: usize,
    /// The brush stroke in cells, [[x, y], …]; one point paints one dab.
    pub points: Vec<[f64; 2]>,
    /// Brush radius in cells; default 2.
    pub radius: Option<f64>,
    /// 0.05 to 1: how much the stroke covers (dabs within one stroke
    /// don't add up); default 1.
    pub strength: Option<f64>,
    /// 0 to 1: how much of the radius is fully covered, the rest fades
    /// out; default 0.5.
    pub hardness: Option<f64>,
    /// Erase instead of painting: the terrain gets transparent there (the
    /// levels below show through in VTTs); `slot` is ignored.
    pub erase: Option<bool>,
    /// Paint on a sheet on this layer (by name) instead of the ground
    /// terrain, with the sheet's own slots (set_terrain_slot with the same
    /// layer and above).
    pub layer: Option<String>,
    /// The sheet right above this object (see set_terrain_slot).
    pub above: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RemovePaint {
    /// The layer (by name) of the sheet.
    pub layer: Option<String>,
    /// The object the sheet lies on; absent: the layer's sheet under all
    /// its objects.
    pub above: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PaintLiquid {
    /// "water" (default), "lava", "swamp" or "acid". Erasing without a
    /// kind removes every liquid.
    pub kind: Option<String>,
    /// The brush stroke in cells, [[x, y], …].
    pub points: Vec<[f64; 2]>,
    /// Brush radius in cells; default 2.
    pub radius: Option<f64>,
    /// Remove liquid instead (every kind unless `kind` is given).
    pub erase: Option<bool>,
    /// The layer (by name) to paint or erase on: above its floors, under
    /// its objects; default "ground", above the Floor layers at the bottom.
    pub layer: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddNote {
    /// Position in cells.
    pub x: f64,
    pub y: f64,
    /// The note's key (default: the next number).
    pub key: Option<String>,
    pub title: Option<String>,
    /// Text to read to the players.
    pub read_aloud: Option<String>,
    /// Notes only the GM sees.
    pub gm_notes: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditNote {
    /// The note's id.
    pub id: String,
    pub key: Option<String>,
    pub title: Option<String>,
    pub read_aloud: Option<String>,
    pub gm_notes: Option<String>,
    /// Move it to [x, y] (cells).
    pub position: Option<[f64; 2]>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddPortal {
    /// The entrance on the current level, [x, y, width, height] in cells.
    pub entrance: [f64; 4],
    /// Where it leads, [x, y, width, height] in cells; none: unlinked.
    pub target: Option<[f64; 4]>,
    /// The level the target is on (stairs); default the current level.
    pub target_level: Option<String>,
    /// Its name; default "Portal <n>".
    pub label: Option<String>,
    /// "enter" (default), "interact" or "gm".
    pub trigger: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditLight {
    /// The light's id.
    pub id: String,
    /// Move it to [x, y] (cells).
    pub position: Option<[f64; 2]>,
    /// Bright radius in cells.
    pub bright: Option<f64>,
    /// Dim radius in cells.
    pub dim: Option<f64>,
    /// "#rrggbb".
    pub color: Option<String>,
    /// Switch it on or off.
    pub on: Option<bool>,
    /// Beam width in degrees, 1 to 360 (360 = all around).
    pub angle: Option<f64>,
    /// Where the beam points, degrees clockwise from straight down
    /// (90 = left, 180 = up, 270 = right).
    pub rotation: Option<f64>,
    /// How it moves in VTTs that animate lights (Foundry's names), e.g.
    /// "flame" (a torch), "torch" (flickering), "pulse", "fog", "fairy",
    /// "ghost", "starlight"; "none": steady.
    pub animation: Option<String>,
    /// Animation speed 0–10 (default 5).
    pub animation_speed: Option<f64>,
    /// Animation intensity 1–10 (default 5).
    pub animation_intensity: Option<f64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditDoor {
    /// The door's id.
    pub id: String,
    /// "door", "window", "secret", "portcullis" or "gate".
    pub kind: Option<String>,
    /// Open (true) or close (false) it.
    pub open: Option<bool>,
    /// Break it (true: an opening for good, a breach if it has no image;
    /// a broken window still keeps tokens out) or repair it (false: closed).
    pub broken: Option<bool>,
    /// Width in cells, around its middle.
    pub width: Option<f64>,
    /// The sound it makes in VTTs that play one (as in add_door);
    /// "default": the VTT's.
    pub sound: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteElements {
    /// "walls", "doors", "lights", "notes", "paths", "fills" or "portals".
    pub kind: String,
    /// Their ids.
    pub ids: Vec<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SelectObjects {
    /// The objects to select in the app (empty: select nothing).
    pub ids: Vec<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetMap {
    /// New width in cells (keeps the top-left corner).
    pub width: Option<f64>,
    /// New height in cells.
    pub height: Option<f64>,
    /// "square", "hex_row", "hex_column" or "none".
    pub grid: Option<String>,
    /// How much distance one cell stands for (e.g. 5 feet).
    pub cell_size: Option<f64>,
    /// 0 (daylight) to 1 (night) without lights; used by VTT exports.
    pub darkness: Option<f64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScatterObjects {
    /// Asset hashes to mix (one picked at random per copy).
    pub assets: Vec<String>,
    /// Colour per asset (same order; "#rrggbb" or null) for colourable assets.
    pub colors: Option<Vec<Option<String>>>,
    /// The brush stroke in cells, [[x, y], …]: the points are joined into
    /// one stroke covering everything between them (a single point is one
    /// dab). For separate spots use `separate` or one call per spot.
    pub points: Vec<[f64; 2]>,
    /// Scatter one dab at each point only, not along the lines between
    /// them (e.g. clumps in a few corners); default false.
    pub separate: Option<bool>,
    /// Brush radius in cells; default 3.
    pub radius: Option<f64>,
    /// Copies per square cell under the brush; default 0.3. A dab places
    /// about density × 3.14 × radius², a stroke about density × (length ×
    /// 2 × radius + 3.14 × radius²) (fewer where copies would touch).
    pub density: Option<f64>,
    /// Random size change, e.g. 0.15 = ±15 %; default 0.15.
    pub scale_jitter: Option<f64>,
    /// Seed for repeatable results; default 1.
    pub seed: Option<u64>,
    /// The layer's name (e.g. "Overhead"); default the app's object layer.
    pub layer: Option<String>,
    /// Remove instead: copies of these assets on the layer whose centre
    /// lies under the brush go (like Shift-drag with the Scatter brush).
    pub erase: Option<bool>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditLevel {
    /// The level's current name.
    pub name: String,
    /// Its new name.
    pub new_name: Option<String>,
    /// Elevation of its floor, in the grid's unit (e.g. ft; negative below ground).
    pub elevation: Option<f64>,
    /// Height up to the next floor, in the grid's unit (above 0).
    pub height: Option<f64>,
    /// Remove all its painted terrain, so it is transparent where nothing
    /// else is drawn (upper levels in VTTs).
    pub remove_terrain: Option<bool>,
    /// Remove all its liquid (water, lava, swamp, acid).
    pub remove_liquids: Option<bool>,
    /// Remove the level with what is only on it.
    pub remove: Option<bool>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetLayer {
    /// The layer's name (as get_map lists it).
    pub name: String,
    /// Show (true) or hide (false) it.
    pub visible: bool,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PreviewAssets {
    /// Asset hashes from search_assets, at most 12.
    pub assets: Vec<String>,
    /// Longest side of each thumbnail in pixels; default 128, at most 256.
    pub size: Option<u32>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LocateAsset {
    /// The asset's hash (from search_assets, or an object's asset in get_map).
    pub asset: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AssetOverview {
    /// Only count assets matching these search words; empty = the whole library.
    pub query: Option<String>,
    /// Only count this category.
    pub category: Option<String>,
    /// List this tag set's tags (by name, as the overview lists the sets).
    pub tag_set: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditWall {
    /// The wall's id.
    pub id: String,
    /// New corner points in cells, at least two; its doors move along.
    pub points: Option<Vec<[f64; 2]>>,
    /// What it blocks: "wall", "terrain", "invisible" or "ethereal".
    pub blocks: Option<String>,
    /// A wall texture's hash to draw it with, or "none" for a logical wall only.
    pub texture: Option<String>,
    /// How thick it is drawn, in cells; 0 = as thick as its texture is high.
    pub thickness: Option<f64>,
    /// Whether it casts a soft shadow where it is drawn.
    pub shadow: Option<bool>,
    /// Block only what comes from one side: "left" or "right" as seen on
    /// the map walking from its first point to its last, "both" (default).
    pub one_way: Option<String>,
    /// Let sight and light pass depending on the source's distance: "near"
    /// (pass when closer than proximity_distance, e.g. a window you look
    /// through up close), "far" (pass from farther away: blocks only up
    /// close) or "none".
    pub proximity: Option<String>,
    /// The proximity distance in cells (default 2).
    pub proximity_distance: Option<f64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditPath {
    /// The path's id.
    pub id: String,
    /// New points in cells, at least two.
    pub points: Option<Vec<[f64; 2]>>,
    /// Width in cells.
    pub width: Option<f64>,
    /// Another path texture's hash.
    pub texture: Option<String>,
    /// Drawn as a smooth curve (true) or with corners.
    pub smooth: Option<bool>,
    /// 0 to 1: how soft its edges are.
    pub fade: Option<f64>,
    /// Joined into a loop.
    pub closed: Option<bool>,
    /// Move it onto this layer (by name), or to the "ground".
    pub layer: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditFill {
    /// The fill's id.
    pub id: String,
    /// New outline in cells, [[x, y], …]; or use `rect`.
    pub polygon: Option<Vec<[f64; 2]>>,
    /// New outline as [x, y, width, height] in cells.
    pub rect: Option<[f64; 4]>,
    /// Another floor texture's hash.
    pub texture: Option<String>,
    /// Texture scale.
    pub scale: Option<f64>,
    /// Turns the texture (not the outline), degrees clockwise.
    pub rotation: Option<f64>,
    /// 0 to 1: how much darker it is drawn, keeping its colours (e.g. the
    /// roof side away from the sun).
    pub shade: Option<f64>,
    /// Tint "#rrggbb", or "none" to remove it.
    pub color: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditPortal {
    /// The portal's id.
    pub id: String,
    /// Its name.
    pub label: Option<String>,
    /// "enter", "interact" or "gm".
    pub trigger: Option<String>,
    /// Move the entrance to [x, y, width, height] in cells.
    pub entrance: Option<[f64; 4]>,
    /// Move its same-map target to [x, y, width, height] in cells (on the
    /// level it is on); a portal without a target gets one on this level.
    pub target: Option<[f64; 4]>,
    /// Remove its target (unlinked).
    pub unlink: Option<bool>,
    /// Usable both ways.
    pub bidirectional: Option<bool>,
    /// Switched on (true) or off.
    pub active: Option<bool>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StampPrefab {
    /// The prefab's name or key (list_prefabs lists them).
    pub prefab: String,
    /// Centre in cells.
    pub x: f64,
    pub y: f64,
    /// Clockwise turn in degrees; default 0.
    pub rotation: Option<f64>,
    /// The layer's name for its objects; default the app's object layer.
    pub layer: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SavePrefab {
    /// The prefab's name.
    pub name: String,
    /// The objects it holds (their ids).
    pub objects: Vec<String>,
    /// Lights it carries along (their ids); default none.
    pub lights: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SaveMap {
    /// Save to this file (".slothmap"); default the map's own file.
    pub path: Option<String>,
    /// Replace an existing file at `path`; ask the user first.
    pub overwrite: Option<bool>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenMap {
    /// The map file (".slothmap", or another tool's map the app imports,
    /// e.g. ".dungeondraft_map").
    pub path: String,
    /// Drop unsaved changes of the open map; ask the user first.
    pub discard_changes: Option<bool>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NewMap {
    /// Width in cells.
    pub width: f64,
    /// Height in cells.
    pub height: f64,
    /// Drop unsaved changes of the open map; ask the user first.
    pub discard_changes: Option<bool>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportMap {
    /// The file to write; its extension picks the format (list in the
    /// error when it fits none), e.g. ".dd2vtt", ".png" or ".webp".
    pub path: String,
    /// How the images are written: "png" (default, read by every VTT),
    /// "webp" (smaller, no loss) or "jpg" (smallest). A .png, .webp or
    /// .jpg path says it already.
    pub images: Option<String>,
    /// Pixels per cell; default 100, at most 256.
    pub pixels_per_cell: Option<u32>,
    /// Replace existing files (the one named or any other the export
    /// writes, e.g. level images); ask the user first.
    pub overwrite: Option<bool>,
}

/// A level to print.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PrintLevel {
    /// The level's name.
    pub level: String,
    /// "front" (default), "back" of the poster (printed on both sides), or
    /// "overlay": cut-out pieces to lay on the level below it.
    pub side: Option<String>,
    /// Print its roof (Overhead layers) as a lift-off overlay instead of
    /// on it. Default false.
    pub roof_overlay: Option<bool>,
}

#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PrintMap {
    /// The PDF to write.
    pub path: String,
    /// The levels to print. Default: the current one.
    pub levels: Option<Vec<PrintLevel>>,
    /// One poster per level instead of all on one. Default false.
    pub separate: Option<bool>,
    /// The size of the glued poster, e.g. "A1" or "ANSI D". Default: the
    /// smallest that fits.
    pub poster: Option<String>,
    /// The paper in the user's printer, e.g. "A4" (default) or "Letter".
    pub paper: Option<String>,
    /// Shrink or enlarge the map to fill the poster (without one: a single
    /// sheet of paper), for maps not played on with miniatures.
    pub fit: Option<bool>,
    /// The size of a square in mm. Default 25.4 (one inch, for
    /// miniatures).
    pub square_mm: Option<f64>,
    /// "colour" (default), "greyscale" or "ink_saving" (light greyscale).
    pub colour: Option<String>,
    /// 150, 200 or 300 (default) dots per inch.
    pub dpi: Option<u32>,
    /// Draw the grid. Default true.
    pub grid: Option<bool>,
    /// Draw walls as black lines. Default false.
    pub wall_lines: Option<bool>,
    /// Print each level's name below it. Default true.
    pub names: Option<bool>,
    /// The border the printer can't print on. Default 5.
    pub margin_mm: Option<f64>,
    /// How far sheets overlap for gluing. Default 10.
    pub glue_mm: Option<f64>,
    /// Both sides: the printer turns the paper over its short edge.
    /// Default false (long edge).
    pub flip_short_edge: Option<bool>,
    /// Replace an existing file; ask the user first.
    pub overwrite: Option<bool>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SendMap {
    /// The scene's name in the VTT; renames the map (one undo step, kept
    /// for the next send). Default: the map's name.
    pub scene_name: Option<String>,
    /// The VTT folder to put the scene in, nested with "/", e.g.
    /// "Campaign/Act 1"; missing folders are created. Default: a new scene
    /// at the top level, a sent one stays where it is.
    pub folder: Option<String>,
    /// Make it the scene the players see (it changes their screens); ask
    /// the user first. Default false.
    pub activate: Option<bool>,
    /// Pixels per cell; default 100, at most 256.
    pub pixels_per_cell: Option<u32>,
    /// Update the scene sent there before (its walls, doors, lights and
    /// images are replaced; tokens and notes stay); ask the user first.
    pub update: Option<bool>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddLayer {
    /// The new layer's name.
    pub name: String,
    /// Its role: "floor", "objects" (default), "overhead" or "gm".
    pub kind: Option<String>,
    /// Put it right above this layer (by name); default on top.
    pub above: Option<String>,
    /// Its objects go to Foundry as tiles of their own instead of into the
    /// image (hidden ones on "gm" layers, revealed in play); default: only
    /// "gm" layers. Not for "overhead" layers.
    pub tiles: Option<bool>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditLayer {
    /// The layer's name.
    pub name: String,
    /// Its new name.
    pub new_name: Option<String>,
    /// Its role: "floor", "objects", "overhead" or "gm".
    pub kind: Option<String>,
    /// Show (true) or hide (false) it.
    pub visible: Option<bool>,
    /// Lock (true) it: nothing on it can be changed until it is unlocked
    /// (false). Unlock a layer the user locked only if they ask for it.
    pub locked: Option<bool>,
    /// 0 to 1.
    pub opacity: Option<f64>,
    /// Its objects go to Foundry as tiles of their own (true) or into the
    /// image (false); "gm" layers' tiles are hidden until revealed.
    pub tiles: Option<bool>,
    /// Move it this many places up (drawn later) or down (negative).
    pub move_by: Option<i32>,
    /// Remove it; its objects and fills move to the layer below.
    pub remove: Option<bool>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MoveToLevel {
    /// The level to move them to (its name, as get_map lists it).
    pub level: String,
    /// Objects to move (their ids).
    pub objects: Option<Vec<String>>,
    /// Floor fills to move (their ids).
    pub fills: Option<Vec<String>>,
    /// Paths to move (their ids).
    pub paths: Option<Vec<String>>,
    /// Walls to move, with their doors (their ids).
    pub walls: Option<Vec<String>>,
    /// Lights to move (their ids).
    pub lights: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MoveToLayer {
    /// The layer's name.
    pub layer: String,
    /// Objects to move (their ids).
    pub objects: Option<Vec<String>>,
    /// Floor fills to move (their ids).
    pub fills: Option<Vec<String>>,
    /// Paths to move (their ids); edit_path with layer "ground" takes one
    /// off the layers.
    pub paths: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BreakObject {
    /// The object to break (its id).
    pub id: String,
    /// Impact points in cells, [[x, y], …]: cracks radiate from them, small
    /// shards near them. Give these or `line`.
    pub impacts: Option<Vec<[f64; 2]>>,
    /// A crack line in cells, [[x, y], …] (at least two points) to split
    /// the object along, with a few branch cracks.
    pub line: Option<Vec<[f64; 2]>>,
    /// Roughly how many pieces, 3 to 40; default 8.
    pub pieces: Option<u32>,
    /// 0 to 1: how jagged the cracks are; default 0.5.
    pub roughness: Option<f64>,
    /// Pattern seed; another value gives another crack pattern; default 1.
    pub seed: Option<u64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ArrangeObjects {
    /// The objects' ids (list_objects).
    pub ids: Vec<String>,
    /// "back" (one step, below the next lower object they overlap),
    /// "forward" (one step up), "to_back" (below every object of their
    /// layer) or "to_front".
    pub how: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DuplicateObjects {
    /// The objects' ids (list_objects).
    pub ids: Vec<String>,
    /// Offset of the copies in cells; default 1.
    pub dx: Option<f64>,
    /// Offset of the copies in cells; default 1.
    pub dy: Option<f64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MovePaint {
    /// The sheet's layer (by name).
    pub layer: Option<String>,
    /// The object the sheet lies on; absent: the layer's sheet under all
    /// its objects.
    pub above: Option<String>,
    /// "up" (over the next object of its layer) or "down" (under the
    /// object it lies on).
    pub direction: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckWalls {
    /// Cut the redundant pieces of overlapping walls (overlaps where both
    /// walls have a door are left alone). One undo step.
    pub fix: Option<bool>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LinkPortal {
    /// The portal's id (list_elements kind "portals").
    pub id: String,
    /// The other map (absolute path to a .slothmap).
    pub map: String,
    /// The portal there to arrive at, by label; may be left out if the
    /// other map has only one. Answers with the choices otherwise.
    pub target: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScaleLights {
    /// Factor for every light's bright and dim radius on the current
    /// level, e.g. 0.5 or 2 (0.25 to 4).
    pub factor: f64,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeletePrefab {
    /// The prefab's name or key (list_prefabs).
    pub prefab: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditPrefab {
    /// The prefab's name or key (list_prefabs).
    pub prefab: String,
    /// Take every copy of this asset (hash) out of it.
    pub remove_asset: Option<String>,
    /// Take its lights out.
    pub remove_lights: Option<bool>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SelectElement {
    /// "wall", "door", "light", "note", "path", "fill" or "portal".
    pub kind: String,
    /// Its id (list_elements); absent: select none of that kind.
    pub id: Option<String>,
}
