//! Use case: levels (floors) of a map (ADR-0032): add, switch, rename and
//! remove them. Each step is one undo step.

use mapsloth_domain::{
    command::{
        AddLevelCommand, Command, CommandError, CompositeCommand, RemoveDoorCommand,
        RemoveLevelCommand, RemoveLightCommand, RemoveNoteCommand, RemovePortalCommand,
        RemoveWallCommand, SetLevelInfoCommand, SetLightCommand, SetNoteCommand, SetPortalCommand,
        SetWallCommand, SwitchLevelCommand,
    },
    id::{LayerId, LevelId},
    level::{Level, LevelInfo},
    opaque::Opaque,
    portal::Target,
    scene::{Layer, LayerKind, Scene},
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

/// Adds an empty level named `name` above the current one and switches
/// to it. One undo step.
pub fn add_level(
    editor: &mut SceneEditor,
    ids: &mut dyn IdGenerator,
    name: &str,
) -> Result<LevelId, CommandError> {
    let scene = editor.scene();
    let id = LevelId(ids.next_id());
    let below = &scene.level;
    let level = Level {
        info: LevelInfo {
            id,
            name: name.to_string(),
            elevation: below.elevation + below.height,
            height: below.height,
        },
        layers: standard_layers(ids),
        objects: Vec::new(),
        fills: Vec::new(),
        terrain: None,
        fluids: Vec::new(),
        paths: Vec::new(),
        opaque: Opaque::default(),
    };
    let mut commands = pin_to_current(scene);
    commands.push(Box::new(AddLevelCommand {
        level,
        at: scene.level_index + 1,
    }));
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

#[cfg(test)]
mod tests {
    use mapsloth_domain::{
        color::Appearance,
        geometry::{Point, Rect},
        scene::ContentHash,
        wall::Blocking,
    };

    use super::*;
    use crate::{
        document::{Document, new_scene},
        portals,
        ports::SequentialIdGenerator,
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
