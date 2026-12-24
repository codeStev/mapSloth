//! Use case: levels (floors) of a map (ADR-0032): add, switch, rename and
//! remove them. Each step is one undo step.

use mapsloth_domain::{
    command::{
        AddFillCommand, AddLayerCommand, AddLevelCommand, AddPathCommand, Command, CommandError,
        CompositeCommand, PlaceObjectCommand, RemoveDoorCommand, RemoveFillCommand,
        RemoveLevelCommand, RemoveLightCommand, RemoveNoteCommand, RemoveObjectCommand,
        RemovePathCommand, RemovePortalCommand, RemoveWallCommand, SetFluidsCommand,
        SetLevelInfoCommand, SetLightCommand, SetNoteCommand, SetPortalCommand, SetTerrainCommand,
        SetWallCommand, SwitchLevelCommand,
    },
    id::{FillId, LayerId, LevelId, LightId, ObjectId, PathId, WallId},
    level::{Level, LevelInfo, on_level},
    opaque::Opaque,
    portal::Target,
    scene::{Layer, LayerKind, Scene},
    terrain::Surface,
};

use crate::{editor::SceneEditor, ports::IdGenerator};

/// Commands giving every element without a level set the current level
/// (before a second level exists, empty sets meant "the only level").
fn pin_to_current(scene: &Scene) -> Vec<Box<dyn Command>> {
    let level = scene.level.id;
    let mut out: Vec<Box<dyn Command>> = Vec::new();
    for w in scene.walls.iter().filter(|w| w.levels.is_empty()) {
        let mut wall = w.clone();
        wall.levels = vec![level];
        out.push(Box::new(SetWallCommand { wall }));
    }
    for l in scene.lights.iter().filter(|l| l.levels.is_empty()) {
        let mut light = l.clone();
        light.levels = vec![level];
        out.push(Box::new(SetLightCommand { light }));
    }
    for n in scene.notes.iter().filter(|n| n.levels.is_empty()) {
        let mut note = n.clone();
        note.levels = vec![level];
        out.push(Box::new(SetNoteCommand { note }));
    }
    for p in scene.portals.iter().filter(|p| p.levels.is_empty()) {
        let mut portal = p.clone();
        portal.levels = vec![level];
        out.push(Box::new(SetPortalCommand { portal }));
    }
    out
}

/// The standard layers of a new level: floor, objects, overhead, GM.
fn standard_layers(ids: &mut dyn IdGenerator) -> Vec<Layer> {
    [
        ("Floor", LayerKind::Raster),
        ("Objects", LayerKind::Objects),
        ("Overhead", LayerKind::Overhead),
        ("GM", LayerKind::Gm),
    ]
    .into_iter()
    .map(|(name, kind)| Layer::new(LayerId(ids.next_id()), name, kind))
    .collect()
}

/// Whether a level is below the ground (its floor below 0).
pub fn below_ground(level: &LevelInfo) -> bool {
    level.elevation < 0.0
}

/// The levels `level` looks down on (ADR-0052): the lower ones on its own
/// side of the ground, lowest first. Levels above the ground look down to
/// the ground, never into the underground; underground levels look down
/// on deeper ones.
pub fn looks_down_on<'a>(all: &[&'a LevelInfo], level: &LevelInfo) -> Vec<&'a LevelInfo> {
    let mut out: Vec<&LevelInfo> = all
        .iter()
        .copied()
        .filter(|l| {
            l.id != level.id
                && below_ground(l) == below_ground(level)
                && l.elevation < level.elevation
        })
        .collect();
    out.sort_by(|a, b| a.elevation.total_cmp(&b.elevation));
    out
}

/// Whether `level` is the lowest on its side of the ground: the base that
/// is drawn opaque (the others are see-through where nothing is drawn).
pub fn is_base(all: &[&LevelInfo], level: &LevelInfo) -> bool {
    looks_down_on(all, level).is_empty()
}

/// Adds an empty level named `name` above the current one and switches
/// to it. One undo step.
pub fn add_level(
    editor: &mut SceneEditor,
    ids: &mut dyn IdGenerator,
    name: &str,
) -> Result<LevelId, CommandError> {
    insert_level(editor, ids, name, false)
}

/// Adds an empty level named `name` below the current one (a cellar) and
/// switches to it. One undo step.
pub fn add_level_below(
    editor: &mut SceneEditor,
    ids: &mut dyn IdGenerator,
    name: &str,
) -> Result<LevelId, CommandError> {
    insert_level(editor, ids, name, true)
}

/// A new level next to the current one, as high as it: right above it
/// (on its ceiling) or right below it (ceiling at its floor).
fn insert_level(
    editor: &mut SceneEditor,
    ids: &mut dyn IdGenerator,
    name: &str,
    below: bool,
) -> Result<LevelId, CommandError> {
    let scene = editor.scene();
    let id = LevelId(ids.next_id());
    let here = &scene.level;
    let (elevation, at) = if below {
        (here.elevation - here.height, scene.level_index)
    } else {
        (here.elevation + here.height, scene.level_index + 1)
    };
    let level = Level {
        info: LevelInfo {
            id,
            name: name.to_string(),
            elevation,
            height: here.height,
        },
        layers: standard_layers(ids),
        objects: Vec::new(),
        fills: Vec::new(),
        terrain: None,
        paints: Vec::new(),
        fluids: Vec::new(),
        paths: Vec::new(),
        opaque: Opaque::default(),
    };
    let mut commands = pin_to_current(scene);
    commands.push(Box::new(AddLevelCommand { level, at }));
    commands.push(Box::new(SwitchLevelCommand { to: id }));
    editor.execute(&CompositeCommand {
        label: "add level",
        commands,
    })?;
    Ok(id)
}

/// Makes level `id` the current one.
pub fn switch_level(editor: &mut SceneEditor, id: LevelId) -> Result<(), CommandError> {
    if editor.scene().level.id == id {
        return Ok(());
    }
    editor.execute(&SwitchLevelCommand { to: id })
}

/// Renames level `id`.
pub fn rename_level(editor: &mut SceneEditor, id: LevelId, name: &str) -> Result<(), CommandError> {
    let mut info = editor
        .scene()
        .levels()
        .into_iter()
        .find(|l| l.id == id)
        .cloned()
        .ok_or(CommandError::UnknownLevel(id))?;
    if info.name == name {
        return Ok(());
    }
    info.name = name.to_string();
    editor.execute(&SetLevelInfoCommand { info })
}

/// Sets level `id`'s floor elevation and height (in the grid's unit). The
/// level order stays. One undo step; nothing if they didn't change.
pub fn set_level_heights(
    editor: &mut SceneEditor,
    id: LevelId,
    elevation: f64,
    height: f64,
) -> Result<(), CommandError> {
    let mut info = editor
        .scene()
        .levels()
        .into_iter()
        .find(|l| l.id == id)
        .cloned()
        .ok_or(CommandError::UnknownLevel(id))?;
    if info.elevation == elevation && info.height == height {
        return Ok(());
    }
    info.elevation = elevation;
    info.height = height;
    editor.execute(&SetLevelInfoCommand { info })
}

/// What a level holds that [`clear_level`] may clear: checked on the
/// current level (in the scene) or a stored one.
struct Holds<H, S> {
    here: H,
    stored: S,
}

/// Runs `clear` on level `id` (switching there and back if it isn't the
/// current one) if the level `holds` something to clear. One undo step
/// labelled `label`; returns whether it ran.
fn clear_level(
    editor: &mut SceneEditor,
    id: LevelId,
    label: &'static str,
    holds: Holds<impl Fn(&Scene) -> bool, impl Fn(&Level) -> bool>,
    clear: Box<dyn Command>,
) -> Result<bool, CommandError> {
    let scene = editor.scene();
    let here = scene.level.id;
    let has = if here == id {
        (holds.here)(scene)
    } else {
        let level = scene
            .other_levels
            .iter()
            .find(|l| l.info.id == id)
            .ok_or(CommandError::UnknownLevel(id))?;
        (holds.stored)(level)
    };
    if !has {
        return Ok(false);
    }
    let commands: Vec<Box<dyn Command>> = if here == id {
        vec![clear]
    } else {
        vec![
            Box::new(SwitchLevelCommand { to: id }),
            clear,
            Box::new(SwitchLevelCommand { to: here }),
        ]
    };
    editor.execute(&CompositeCommand { label, commands })?;
    Ok(true)
}

/// Removes level `id`'s painted terrain, so the level is transparent where
/// nothing else is drawn (the levels below show through in VTTs). One undo
/// step; returns whether it had terrain.
pub fn remove_terrain(editor: &mut SceneEditor, id: LevelId) -> Result<bool, CommandError> {
    clear_level(
        editor,
        id,
        "remove terrain",
        Holds {
            here: |s: &Scene| s.terrain.is_some(),
            stored: |l: &Level| l.terrain.is_some(),
        },
        Box::new(SetTerrainCommand {
            surface: Surface::Ground,
            terrain: None,
        }),
    )
}

/// Removes all liquid of level `id`. One undo step; returns whether it
/// had any.
pub fn remove_liquids(editor: &mut SceneEditor, id: LevelId) -> Result<bool, CommandError> {
    clear_level(
        editor,
        id,
        "remove liquid",
        Holds {
            here: |s: &Scene| !s.fluids.is_empty(),
            stored: |l: &Level| !l.fluids.is_empty(),
        },
        Box::new(SetFluidsCommand { fluids: Vec::new() }),
    )
}

/// Removes level `id` with what is only on it; elements on several levels
/// just leave it. The current level switches to a neighbor first. The last
/// level can't be removed. One undo step.
pub fn remove_level(editor: &mut SceneEditor, id: LevelId) -> Result<(), CommandError> {
    let scene = editor.scene();
    let all: Vec<LevelId> = scene.levels().iter().map(|l| l.id).collect();
    if all.len() < 2 {
        return Err(CommandError::CurrentLevel(id));
    }
    let position = all
        .iter()
        .position(|l| *l == id)
        .ok_or(CommandError::UnknownLevel(id))?;
    let mut commands: Vec<Box<dyn Command>> = Vec::new();
    if scene.level.id == id {
        let neighbor = if position > 0 {
            all[position - 1]
        } else {
            all[1]
        };
        commands.push(Box::new(SwitchLevelCommand { to: neighbor }));
    }
    let only_here = |levels: &[LevelId]| levels == [id];
    let without = |levels: &[LevelId]| -> Vec<LevelId> {
        levels.iter().copied().filter(|l| *l != id).collect()
    };
    for w in scene.walls.iter().filter(|w| w.levels.contains(&id)) {
        if only_here(&w.levels) {
            for d in scene.doors.iter().filter(|d| d.wall == w.id).rev() {
                commands.push(Box::new(RemoveDoorCommand { id: d.id }));
            }
            commands.push(Box::new(RemoveWallCommand { id: w.id }));
        } else {
            let mut wall = w.clone();
            wall.levels = without(&w.levels);
            commands.push(Box::new(SetWallCommand { wall }));
        }
    }
    for l in scene.lights.iter().filter(|l| l.levels.contains(&id)) {
        if only_here(&l.levels) {
            commands.push(Box::new(RemoveLightCommand { id: l.id }));
        } else {
            let mut light = l.clone();
            light.levels = without(&l.levels);
            commands.push(Box::new(SetLightCommand { light }));
        }
    }
    for n in scene.notes.iter().filter(|n| n.levels.contains(&id)) {
        if only_here(&n.levels) {
            commands.push(Box::new(RemoveNoteCommand { id: n.id }));
        } else {
            let mut note = n.clone();
            note.levels = without(&n.levels);
            commands.push(Box::new(SetNoteCommand { note }));
        }
    }
    for p in scene
        .portals
        .iter()
        .filter(|p| p.levels.contains(&id) && p.target_level() != Some(id))
    {
        if only_here(&p.levels) {
            commands.push(Box::new(RemovePortalCommand { id: p.id }));
        } else {
            let mut portal = p.clone();
            portal.levels = without(&p.levels);
            commands.push(Box::new(SetPortalCommand { portal }));
        }
    }
    // Stairs from other levels up to this one lose their target.
    for p in scene
        .portals
        .iter()
        .filter(|p| p.target_level() == Some(id) && !only_here(&p.levels))
    {
        let mut portal = p.clone();
        portal.levels = without(&p.levels);
        portal.target = Target::None;
        commands.push(Box::new(SetPortalCommand { portal }));
    }
    commands.push(Box::new(RemoveLevelCommand { id }));
    editor.execute(&CompositeCommand {
        label: "remove level",
        commands,
    })
}

/// What moves to another level: art of the current level (objects,
/// fills, paths) and map-wide elements on it (walls with their doors,
/// lights).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Moving {
    /// Objects.
    pub objects: Vec<ObjectId>,
    /// Floor fills.
    pub fills: Vec<FillId>,
    /// Paths.
    pub paths: Vec<PathId>,
    /// Walls (their doors go along).
    pub walls: Vec<WallId>,
    /// Lights.
    pub lights: Vec<LightId>,
}

/// `levels` with the current level `from` replaced by `to` (an element on
/// every level goes to `to` only).
fn relevel(levels: &[LevelId], from: LevelId, to: LevelId) -> Vec<LevelId> {
    if levels.is_empty() {
        return vec![to];
    }
    let mut out: Vec<LevelId> = Vec::with_capacity(levels.len());
    for l in levels.iter().map(|&l| if l == from { to } else { l }) {
        if !out.contains(&l) {
            out.push(l);
        }
    }
    out
}

/// Where art from layer `layer` of the current level goes on level `to`
/// with layers `target`: the layer with the same name and role, else a new
/// copy of it (added to `added`, positioned like the original).
fn target_layer(
    scene: &Scene,
    layer: LayerId,
    target: &[Layer],
    added: &mut Vec<(LayerId, Layer, usize)>,
    ids: &mut dyn IdGenerator,
) -> Result<LayerId, CommandError> {
    if let Some((_, l, _)) = added.iter().find(|(from, _, _)| *from == layer) {
        return Ok(l.id);
    }
    let source = scene
        .layer(layer)
        .ok_or(CommandError::UnknownLayer(layer))?;
    let found = target
        .iter()
        .find(|l| l.kind == source.kind && l.name == source.name);
    if let Some(l) = found {
        return Ok(l.id);
    }
    let mut copy = source.clone();
    copy.id = LayerId(ids.next_id());
    let at = scene
        .layers
        .iter()
        .position(|l| l.id == layer)
        .unwrap_or(0)
        .min(target.len() + added.len());
    let id = copy.id;
    added.push((layer, copy, at));
    Ok(id)
}

/// Moves `what` from the current level to level `to`, keeping ids,
/// positions, draw order and layers (by name and role; a missing layer is
/// added there). The current level stays current. One undo step; returns
/// how many elements moved.
pub fn move_to_level(
    editor: &mut SceneEditor,
    ids: &mut dyn IdGenerator,
    what: &Moving,
    to: LevelId,
) -> Result<usize, CommandError> {
    let scene = editor.scene();
    let from = scene.level.id;
    if from == to {
        return Ok(0);
    }
    let target = scene
        .other_levels
        .iter()
        .find(|l| l.info.id == to)
        .ok_or(CommandError::UnknownLevel(to))?;
    let mut added: Vec<(LayerId, Layer, usize)> = Vec::new();
    let mut leave: Vec<Box<dyn Command>> = Vec::new();
    let mut arrive: Vec<Box<dyn Command>> = Vec::new();
    for o in scene
        .objects
        .iter()
        .filter(|o| what.objects.contains(&o.id))
    {
        let mut object = o.clone();
        object.layer = target_layer(scene, o.layer, &target.layers, &mut added, ids)?;
        leave.push(Box::new(RemoveObjectCommand { id: o.id }));
        arrive.push(Box::new(PlaceObjectCommand::on_top(object)));
    }
    for f in scene.fills.iter().filter(|f| what.fills.contains(&f.id)) {
        let mut fill = f.clone();
        fill.layer = target_layer(scene, f.layer, &target.layers, &mut added, ids)?;
        leave.push(Box::new(RemoveFillCommand { id: f.id }));
        arrive.push(Box::new(AddFillCommand { fill, at: None }));
    }
    for p in scene.paths.iter().filter(|p| what.paths.contains(&p.id)) {
        let mut path = p.clone();
        if let Some(layer) = p.layer {
            path.layer = Some(target_layer(scene, layer, &target.layers, &mut added, ids)?);
        }
        leave.push(Box::new(RemovePathCommand { id: p.id }));
        arrive.push(Box::new(AddPathCommand { path, at: None }));
    }
    let mut shared: Vec<Box<dyn Command>> = Vec::new();
    for w in scene
        .walls
        .iter()
        .filter(|w| what.walls.contains(&w.id) && on_level(&w.levels, from))
    {
        let mut wall = w.clone();
        wall.levels = relevel(&w.levels, from, to);
        shared.push(Box::new(SetWallCommand { wall }));
    }
    for l in scene
        .lights
        .iter()
        .filter(|l| what.lights.contains(&l.id) && on_level(&l.levels, from))
    {
        let mut light = l.clone();
        light.levels = relevel(&l.levels, from, to);
        shared.push(Box::new(SetLightCommand { light }));
    }
    let moved = arrive.len() + shared.len();
    if moved == 0 {
        return Ok(0);
    }
    let mut commands = leave;
    commands.extend(shared);
    commands.push(Box::new(SwitchLevelCommand { to }));
    for (_, layer, at) in added {
        commands.push(Box::new(AddLayerCommand { layer, at }));
    }
    commands.extend(arrive);
    commands.push(Box::new(SwitchLevelCommand { to: from }));
    editor.execute(&CompositeCommand {
        label: "move to level",
        commands,
    })?;
    Ok(moved)
}

#[cfg(test)]
mod tests {
    use mapsloth_domain::{
        color::Appearance,
        geometry::{Point, Rect, Transform},
        scene::ContentHash,
        wall::Blocking,
    };

    use super::*;
    use crate::{
        document::{Document, new_scene, place_object},
        layers, paths, portals,
        ports::SequentialIdGenerator,
        terrain,
        walls::{self, WallSnap},
    };

    fn asset() -> ContentHash {
        ContentHash::parse(&format!("sha256-{}", "c".repeat(64))).unwrap()
    }

    fn wall(doc: &mut Document, ids: &mut SequentialIdGenerator, y: f64) {
        let points = [(0.0, y), (5.0, y)].map(|(x, y)| WallSnap::Grid(Point::new(x, y)));
        walls::add_wall(doc.editor_mut(), ids, &points, Blocking::WALL).unwrap();
    }

    #[test]
    fn each_level_keeps_its_art_and_walls() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let ground = doc.scene().level.id;
        doc.place_object(
            &mut ids,
            asset(),
            Point::new(1.0, 1.0),
            Appearance::default(),
        )
        .unwrap();
        wall(&mut doc, &mut ids, 1.0);
        // Walls from before levels existed belong to every level until a second one is added.
        let mut old = doc.scene().walls[0].clone();
        old.levels.clear();
        doc.editor_mut()
            .execute(&SetWallCommand { wall: old })
            .unwrap();

        let upper = add_level(doc.editor_mut(), &mut ids, "Upper floor").unwrap();
        let scene = doc.scene();
        assert_eq!(scene.level.id, upper);
        assert_eq!(scene.level.elevation, 10.0);
        assert!(
            scene.objects.is_empty(),
            "a new level has its own (empty) art"
        );
        assert_eq!(scene.level_walls().count(), 0, "the old wall stays below");
        wall(&mut doc, &mut ids, 3.0);

        switch_level(doc.editor_mut(), ground).unwrap();
        let scene = doc.scene();
        assert_eq!(scene.objects.len(), 1);
        assert_eq!(scene.level_walls().count(), 1);
        assert_eq!(scene.walls.len(), 2);
        let names: Vec<&str> = scene.levels().iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["Ground floor", "Upper floor"]);
    }

    #[test]
    fn removing_a_level_takes_its_walls_and_undo_restores_everything() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let upper = add_level(doc.editor_mut(), &mut ids, "Upper floor").unwrap();
        wall(&mut doc, &mut ids, 2.0);
        rename_level(doc.editor_mut(), upper, "Attic").unwrap();
        let before = doc.scene().clone();

        remove_level(doc.editor_mut(), upper).unwrap();
        let scene = doc.scene();
        assert_eq!(scene.levels().len(), 1);
        assert_eq!(scene.level.name, "Ground floor", "switched to the neighbor");
        assert!(scene.walls.is_empty(), "the attic's wall went with it");
        let last = scene.level.id;
        assert!(
            remove_level(doc.editor_mut(), last).is_err(),
            "the last level stays"
        );

        doc.editor_mut().undo().unwrap();
        assert_eq!(doc.scene(), &before);
    }

    #[test]
    fn level_order_survives_switching_back_and_forth() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let ground = doc.scene().level.id;
        let first = add_level(doc.editor_mut(), &mut ids, "First").unwrap();
        let second = add_level(doc.editor_mut(), &mut ids, "Second").unwrap();
        for to in [ground, second, first, ground, second] {
            switch_level(doc.editor_mut(), to).unwrap();
            let order: Vec<LevelId> = doc.scene().levels().iter().map(|l| l.id).collect();
            assert_eq!(order, [ground, first, second], "after switching to {to:?}");
            assert_eq!(doc.scene().level.id, to);
        }
    }

    #[test]
    fn selected_art_and_walls_move_to_another_level_in_one_step() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let ground = doc.scene().level.id;
        let upper = add_level(doc.editor_mut(), &mut ids, "Upper floor").unwrap();
        switch_level(doc.editor_mut(), ground).unwrap();
        let objects = doc.object_layer().unwrap();
        let rugs = layers::add_layer(doc.editor_mut(), &mut ids, "Rugs", LayerKind::Objects, None)
            .unwrap();
        let mut place = |doc: &mut Document, layer, x| {
            let t = Transform::at(Point::new(x, 1.0));
            place_object(
                doc.editor_mut(),
                &mut ids,
                layer,
                asset(),
                t,
                Appearance::default(),
            )
            .unwrap()
        };
        let chair = place(&mut doc, objects, 1.0);
        let rug = place(&mut doc, rugs, 2.0);
        let stays = place(&mut doc, objects, 3.0);
        wall(&mut doc, &mut ids, 1.0);
        let wall_id = doc.scene().walls[0].id;
        let runner = |x| vec![Point::new(x, 4.0), Point::new(x, 8.0)];
        let editor = doc.editor_mut();
        let runner = [
            paths::add_path(editor, &mut ids, runner(1.0), 1.0, asset(), Some(rugs)).unwrap(),
            paths::add_path(editor, &mut ids, runner(3.0), 1.0, asset(), None).unwrap(),
        ];
        let before = doc.scene().clone();

        let what = Moving {
            objects: vec![chair, rug],
            paths: runner.to_vec(),
            walls: vec![wall_id],
            ..Moving::default()
        };
        assert_eq!(
            move_to_level(doc.editor_mut(), &mut ids, &what, upper).unwrap(),
            5
        );
        let scene = doc.scene();
        assert_eq!(scene.level.id, ground, "the current level stays");
        let left: Vec<ObjectId> = scene.objects.iter().map(|o| o.id).collect();
        assert_eq!(left, [stays]);
        assert_eq!(scene.level_walls().count(), 0);
        assert_eq!(scene.walls[0].levels, [upper]);

        switch_level(doc.editor_mut(), upper).unwrap();
        let scene = doc.scene();
        let up: Vec<ObjectId> = scene.objects.iter().map(|o| o.id).collect();
        assert_eq!(up, [chair, rug], "ids and order kept");
        let layer_of = |id| {
            let l = scene.object(id).unwrap().layer;
            scene.layer(l).unwrap().name.clone()
        };
        assert_eq!(layer_of(chair), "Objects", "the same-named layer up there");
        assert_eq!(layer_of(rug), "Rugs", "a missing layer is added");
        assert_eq!(scene.level_walls().count(), 1);
        let up_there = scene.path(runner[0]).unwrap().layer.unwrap();
        assert_eq!(scene.layer(up_there).unwrap().name, "Rugs");
        assert_eq!(scene.path(runner[1]).unwrap().layer, None);

        switch_level(doc.editor_mut(), ground).unwrap();
        doc.editor_mut().undo().unwrap();
        doc.editor_mut().undo().unwrap();
        doc.editor_mut().undo().unwrap();
        assert_eq!(doc.scene(), &before, "one undo step");
    }

    #[test]
    fn a_cellar_goes_below_and_heights_can_be_changed() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let ground = doc.scene().level.id;
        let cellar = add_level_below(doc.editor_mut(), &mut ids, "Cellar").unwrap();
        let scene = doc.scene();
        assert_eq!(scene.level.id, cellar, "switched to it");
        assert_eq!(scene.level.elevation, -10.0);
        let order: Vec<LevelId> = scene.levels().iter().map(|l| l.id).collect();
        assert_eq!(order, [cellar, ground], "bottom first");

        set_level_heights(doc.editor_mut(), cellar, -15.0, 15.0).unwrap();
        assert_eq!(doc.scene().level.elevation, -15.0);
        assert_eq!(doc.scene().level.height, 15.0);
        set_level_heights(doc.editor_mut(), ground, 0.0, 12.0).unwrap();
        assert_eq!(doc.scene().levels()[1].height, 12.0, "also another level");
        assert_eq!(
            set_level_heights(doc.editor_mut(), ground, 0.0, 0.0),
            Err(CommandError::InvalidLevelHeight(ground))
        );
        doc.editor_mut().undo().unwrap();
        assert_eq!(doc.scene().levels()[1].height, 10.0);
    }

    #[test]
    fn a_levels_terrain_can_be_removed_from_any_level() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let ground = doc.scene().level.id;
        terrain::ensure_terrain(doc.editor_mut(), Surface::Ground).unwrap();
        add_level(doc.editor_mut(), &mut ids, "Upper").unwrap();
        let upper = doc.scene().level.id;
        assert!(!remove_terrain(doc.editor_mut(), upper).unwrap());

        assert!(remove_terrain(doc.editor_mut(), ground).unwrap());
        assert_eq!(doc.scene().level.name, "Upper", "still on the upper level");
        switch_level(doc.editor_mut(), ground).unwrap();
        assert!(doc.scene().terrain.is_none());
        doc.editor_mut().undo().unwrap();
        doc.editor_mut().undo().unwrap();
        switch_level(doc.editor_mut(), ground).unwrap();
        assert!(doc.scene().terrain.is_some(), "one undo step");
    }

    #[test]
    fn levels_look_down_on_their_side_of_the_ground() {
        let level = |id, elevation| LevelInfo {
            id: LevelId(id),
            name: String::new(),
            elevation,
            height: 10.0,
        };
        let (deep, cellar, ground, upper, roof) = (
            level(1, -20.0),
            level(2, -10.0),
            level(3, 0.0),
            level(4, 10.0),
            level(5, 20.0),
        );
        let all = [&deep, &cellar, &ground, &upper, &roof];
        let ids = |l: &LevelInfo| -> Vec<u128> {
            looks_down_on(&all, l).iter().map(|l| l.id.0).collect()
        };
        assert_eq!(ids(&roof), [3, 4], "down to the ground");
        assert_eq!(
            ids(&ground),
            Vec::<u128>::new(),
            "never into the underground"
        );
        assert_eq!(ids(&cellar), [1], "underground looks deeper");
        assert!(is_base(&all, &ground) && is_base(&all, &deep));
        assert!(!is_base(&all, &cellar) && !is_base(&all, &upper));
    }

    #[test]
    fn removing_a_level_unlinks_stairs_leading_to_it() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let ground = doc.scene().level.id;
        let upper = add_level(doc.editor_mut(), &mut ids, "Upper floor").unwrap();
        let area = Rect::spanning(Point::new(1.0, 1.0), Point::new(2.0, 2.0));
        portals::add_portal(doc.editor_mut(), &mut ids, area, ground, Some(area)).unwrap();

        remove_level(doc.editor_mut(), upper).unwrap();
        let portal = &doc.scene().portals[0];
        assert_eq!(portal.target, Target::None, "the stairs lead nowhere now");
        assert_eq!(portal.levels, [ground], "but stay downstairs");
    }
}
