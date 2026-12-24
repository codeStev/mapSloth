//! Use case: managing a level's layers (ADR-0043): add, rename, change,
//! reorder and remove them, and move art between them. Any layer holds
//! objects, floor fills, paths and liquids; the order is the draw order.

use mapsloth_domain::{
    command::{
        AddLayerCommand, Command, CommandError, CompositeCommand, MoveLayerCommand,
        PlaceObjectCommand, RemoveLayerCommand, RemoveObjectCommand, SetFillCommand,
        SetFluidsCommand, SetLayerCommand, SetPaintCommand, SetPathCommand,
    },
    id::{FillId, LayerId, ObjectId, PathId},
    scene::{Layer, LayerKind, Scene},
};

use crate::{editor::SceneEditor, ports::IdGenerator};

/// How a level is drawn (ADR-0043), as positions in `Scene::layers`:
/// terrain; layers `..ground` (the leading Floor layers); paths and liquids
/// on no layer (ADR-0123) and the grid; layers `ground..`, with wall art just before layer
/// `walls_before` (the first Overhead or GM layer; the length if none).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DrawPlan {
    /// How many layers count as ground.
    pub ground: usize,
    /// The layer wall art is drawn below.
    pub walls_before: usize,
}

/// The [`DrawPlan`] of `scene`'s current level.
pub fn draw_plan(scene: &Scene) -> DrawPlan {
    let layers = &scene.layers;
    let ground = layers
        .iter()
        .take_while(|l| matches!(l.kind, LayerKind::Raster | LayerKind::Vector))
        .count();
    let walls_before = layers
        .iter()
        .position(|l| matches!(l.kind, LayerKind::Overhead | LayerKind::Gm))
        .unwrap_or(layers.len())
        .max(ground);
    DrawPlan {
        ground,
        walls_before,
    }
}

/// The layer new floor fills go on: the first Floor layer, else the bottom one.
pub fn fill_layer(scene: &Scene) -> Option<LayerId> {
    scene
        .layers
        .iter()
        .find(|l| l.kind == LayerKind::Raster)
        .or_else(|| scene.layers.first())
        .map(|l| l.id)
}

/// Adds a layer named `name` of `kind` right above `above` (on top if
/// `None` or unknown). One undo step.
pub fn add_layer(
    editor: &mut SceneEditor,
    ids: &mut dyn IdGenerator,
    name: &str,
    kind: LayerKind,
    above: Option<LayerId>,
) -> Result<LayerId, CommandError> {
    let layers = &editor.scene().layers;
    let at = above
        .and_then(|id| layers.iter().position(|l| l.id == id))
        .map_or(layers.len(), |i| i + 1);
    let id = LayerId(ids.next_id());
    editor.execute(&AddLayerCommand {
        layer: Layer::new(id, name, kind),
        at,
    })?;
    Ok(id)
}

/// Changes layer `id` with `change` (name, kind, visibility, opacity; its
/// id stays). One undo step; nothing if it didn't change.
pub fn edit_layer(
    editor: &mut SceneEditor,
    id: LayerId,
    change: impl FnOnce(&mut Layer),
) -> Result<(), CommandError> {
    let current = editor
        .scene()
        .layer(id)
        .cloned()
        .ok_or(CommandError::UnknownLayer(id))?;
    let mut layer = current.clone();
    change(&mut layer);
    layer.id = id;
    layer.opacity = layer.opacity.clamp(0.0, 1.0);
    if layer == current {
        return Ok(());
    }
    editor.execute(&SetLayerCommand { layer })
}

/// Moves layer `id` `steps` places up (towards the top, drawn later) or
/// down (negative). One undo step; returns whether it moved.
pub fn move_layer(editor: &mut SceneEditor, id: LayerId, steps: i32) -> Result<bool, CommandError> {
    let layers = &editor.scene().layers;
    let from = layers
        .iter()
        .position(|l| l.id == id)
        .ok_or(CommandError::UnknownLayer(id))?;
    let to = (from as i64 + i64::from(steps)).clamp(0, layers.len() as i64 - 1) as usize;
    if to == from {
        return Ok(false);
    }
    editor.execute(&MoveLayerCommand { id, to })?;
    Ok(true)
}

/// Commands putting objects `ids`, `fills` and `paths` on `layer`, keeping
/// their draw order.
fn move_commands(
    scene: &Scene,
    ids: &[ObjectId],
    fills: &[FillId],
    paths: &[PathId],
    layer: LayerId,
) -> Vec<Box<dyn Command>> {
    let mut commands: Vec<Box<dyn Command>> = Vec::new();
    for (index, o) in scene.objects.iter().enumerate() {
        if ids.contains(&o.id) && o.layer != layer {
            let mut object = o.clone();
            object.layer = layer;
            commands.push(Box::new(RemoveObjectCommand { id: o.id }));
            commands.push(Box::new(PlaceObjectCommand {
                object,
                at: Some(index),
            }));
        }
    }
    for f in scene
        .fills
        .iter()
        .filter(|f| fills.contains(&f.id) && f.layer != layer)
    {
        let mut fill = f.clone();
        fill.layer = layer;
        commands.push(Box::new(SetFillCommand { fill }));
    }
    for p in scene
        .paths
        .iter()
        .filter(|p| paths.contains(&p.id) && p.layer != Some(layer))
    {
        let mut path = p.clone();
        path.layer = Some(layer);
        commands.push(Box::new(SetPathCommand { path }));
    }
    commands
}

/// Puts objects `ids`, `fills` and `paths` on `layer`. One undo step; returns
/// how many moved.
pub fn move_to_layer(
    editor: &mut SceneEditor,
    ids: &[ObjectId],
    fills: &[FillId],
    paths: &[PathId],
    layer: LayerId,
) -> Result<usize, CommandError> {
    let scene = editor.scene();
    scene
        .layer(layer)
        .ok_or(CommandError::UnknownLayer(layer))?;
    let commands = move_commands(scene, ids, fills, paths, layer);
    let moved = commands
        .iter()
        .filter(|c| c.label() != "remove object")
        .count();
    if !commands.is_empty() {
        editor.execute(&CompositeCommand {
            label: "move to layer",
            commands,
        })?;
    }
    Ok(moved)
}

/// Removes layer `id`; its objects, fills, paths and liquids move to the layer below it
/// (above it for the bottom layer), its paint is removed with it. The last layer stays. One undo step;
/// returns where the content went.
pub fn remove_layer(editor: &mut SceneEditor, id: LayerId) -> Result<LayerId, CommandError> {
    let scene = editor.scene();
    let layers = &scene.layers;
    let at = layers
        .iter()
        .position(|l| l.id == id)
        .ok_or(CommandError::UnknownLayer(id))?;
    if layers.len() < 2 {
        return Err(CommandError::LayerInUse(id));
    }
    let to = if at > 0 {
        layers[at - 1].id
    } else {
        layers[1].id
    };
    let objects: Vec<ObjectId> = scene
        .objects
        .iter()
        .filter(|o| o.layer == id)
        .map(|o| o.id)
        .collect();
    let fills: Vec<FillId> = scene
        .fills
        .iter()
        .filter(|f| f.layer == id)
        .map(|f| f.id)
        .collect();
    let paths: Vec<PathId> = scene.paths_on(Some(id)).map(|p| p.id).collect();
    let mut commands = move_commands(scene, &objects, &fills, &paths, to);
    if scene.fluids_on(Some(id)).next().is_some() {
        let mut fluids = scene.fluids.clone();
        for f in fluids.iter_mut().filter(|f| f.layer == Some(id)) {
            f.layer = Some(to);
        }
        commands.push(Box::new(SetFluidsCommand { fluids }));
    }
    // Its paint sheets can't move onto another layer: they go with it.
    for p in scene.paints_on(id) {
        commands.push(Box::new(SetPaintCommand {
            id: p.id,
            paint: None,
            at: None,
        }));
    }
    commands.push(Box::new(RemoveLayerCommand { id }));
    editor.execute(&CompositeCommand {
        label: "remove layer",
        commands,
    })?;
    Ok(to)
}

#[cfg(test)]
mod tests {
    use mapsloth_domain::{
        color::{Appearance, Color},
        fluid::FluidKind,
        geometry::{Point, Transform},
        scene::ContentHash,
    };

    use super::*;
    use crate::{
        document::{Document, new_scene, place_object},
        fills::add_fill,
        fluids::{self, FluidField, LiquidBrush},
        paths,
        ports::SequentialIdGenerator,
        terrain::{set_slot_color, sheet},
    };
    use mapsloth_domain::terrain::Surface;

    fn asset() -> ContentHash {
        ContentHash::parse(&format!("sha256-{}", "a".repeat(64))).unwrap()
    }

    fn names(doc: &Document) -> Vec<String> {
        doc.scene().layers.iter().map(|l| l.name.clone()).collect()
    }

    #[test]
    fn layers_are_added_above_reordered_renamed_and_removed() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let objects = doc.object_layer().unwrap();
        let rugs = add_layer(
            doc.editor_mut(),
            &mut ids,
            "Rugs",
            LayerKind::Objects,
            Some(objects),
        )
        .unwrap();
        assert_eq!(names(&doc), ["Floor", "Objects", "Rugs", "Overhead", "GM"]);
        assert!(move_layer(doc.editor_mut(), rugs, -1).unwrap());
        assert_eq!(names(&doc), ["Floor", "Rugs", "Objects", "Overhead", "GM"]);
        assert!(
            move_layer(doc.editor_mut(), rugs, -5).unwrap(),
            "clamped to the bottom"
        );
        assert_eq!(names(&doc)[0], "Rugs");
        assert!(
            !move_layer(doc.editor_mut(), rugs, -1).unwrap(),
            "already at the bottom"
        );
        move_layer(doc.editor_mut(), rugs, 2).unwrap();
        edit_layer(doc.editor_mut(), rugs, |l| l.name = "Carpets".into()).unwrap();
        assert!(names(&doc).contains(&"Carpets".to_string()));

        // Removing it keeps its content, on the layer below.
        let t = Transform::at(Point::new(1.0, 1.0));
        let rug = place_object(
            doc.editor_mut(),
            &mut ids,
            rugs,
            asset(),
            t,
            Appearance::default(),
        )
        .unwrap();
        let square = vec![
            Point::new(0.0, 0.0),
            Point::new(1.0, 0.0),
            Point::new(1.0, 1.0),
        ];
        let fill = add_fill(doc.editor_mut(), &mut ids, asset(), square, 1.0, None).unwrap();
        move_to_layer(doc.editor_mut(), &[], &[fill], &[], rugs).unwrap();
        let points = vec![Point::new(0.0, 0.0), Point::new(3.0, 0.0)];
        let path = paths::add_path(doc.editor_mut(), &mut ids, points, 1.0, asset(), None).unwrap();
        move_to_layer(doc.editor_mut(), &[], &[], &[path], rugs).unwrap();
        let brush = LiquidBrush {
            center: Point::new(5.0, 5.0),
            radius: 2.0,
            kind: FluidKind::Water,
            layer: Some(rugs),
            erase: false,
        };
        let mut field = FluidField::of_kind(doc.scene(), &FluidKind::Water, Some(rugs));
        fluids::paint(doc.editor_mut(), &mut ids, &mut field, &brush).unwrap();
        let below = remove_layer(doc.editor_mut(), rugs).unwrap();
        let scene = doc.scene();
        assert!(scene.layer(rugs).is_none());
        assert_eq!(scene.object(rug).unwrap().layer, below);
        assert_eq!(scene.fill(fill).unwrap().layer, below);
        assert_eq!(scene.path(path).unwrap().layer, Some(below));
        assert_eq!(scene.fluids[0].layer, Some(below));
        doc.editor_mut().undo().unwrap();
        assert_eq!(
            doc.scene().object(rug).unwrap().layer,
            rugs,
            "one undo step"
        );
    }

    #[test]
    fn floor_layers_come_first_and_walls_go_below_overhead() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        // Floor, Objects, Overhead, GM.
        assert_eq!(
            draw_plan(doc.scene()),
            DrawPlan {
                ground: 1,
                walls_before: 2
            }
        );
        let floor = doc.scene().layers[0].id;
        add_layer(
            doc.editor_mut(),
            &mut ids,
            "Rugs",
            LayerKind::Raster,
            Some(floor),
        )
        .unwrap();
        assert_eq!(draw_plan(doc.scene()).ground, 2);
    }

    #[test]
    fn objects_move_to_another_layer_keeping_their_order() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let objects = doc.object_layer().unwrap();
        let overhead = doc.scene().layers[2].id;
        let t = Transform::at(Point::new(1.0, 1.0));
        let placed: Vec<ObjectId> = (0..3)
            .map(|_| {
                place_object(
                    doc.editor_mut(),
                    &mut ids,
                    objects,
                    asset(),
                    t,
                    Appearance::default(),
                )
                .unwrap()
            })
            .collect();
        let moved = move_to_layer(doc.editor_mut(), &placed[..2], &[], &[], overhead).unwrap();
        assert_eq!(moved, 2);
        let order: Vec<ObjectId> = doc.scene().objects.iter().map(|o| o.id).collect();
        assert_eq!(order, placed, "draw order kept");
        assert_eq!(doc.scene().object(placed[0]).unwrap().layer, overhead);
        assert_eq!(doc.scene().object(placed[2]).unwrap().layer, objects);
    }

    #[test]
    fn removing_a_layer_takes_its_paint_along_in_one_step() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let layer = doc.object_layer().unwrap();
        let id = sheet(doc.editor_mut(), &mut ids, layer, None).unwrap();
        set_slot_color(doc.editor_mut(), Surface::Paint(id), 0, Color::rgb(1, 2, 3)).unwrap();
        let before = doc.scene().clone();
        remove_layer(doc.editor_mut(), layer).unwrap();
        assert!(doc.scene().paints.is_empty() && doc.scene().layer(layer).is_none());
        assert!(doc.editor_mut().undo().unwrap());
        assert_eq!(doc.scene(), &before, "one undo step brings both back");
    }
}
