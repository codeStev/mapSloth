//! Use case: the stacking order of objects within their layer. One step
//! moves an object past the next object it overlaps (moving past objects
//! elsewhere on the map would change nothing visible); to the back puts it
//! right above the floors and terrain, to the front on top of its layer.

use mapsloth_domain::{
    command::{Command, CommandError, CompositeCommand, PlaceObjectCommand, RemoveObjectCommand},
    geometry::{Point, Rect},
    id::ObjectId,
    scene::{PlacedObject, Scene},
};

use crate::{editor::SceneEditor, ports::AssetLookup};

/// Visible objects at `p`, topmost first (for picking one under another).
pub fn objects_at(scene: &Scene, assets: &dyn AssetLookup, p: Point) -> Vec<ObjectId> {
    let mut found: Vec<ObjectId> = scene
        .visible_objects()
        .filter(|o| o.transform.contains(assets.base_size(&o.asset), p))
        .map(|o| o.id)
        .collect();
    found.reverse();
    found
}

/// Where an object goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrange {
    /// Below the next lower object it overlaps.
    Backward,
    /// Above the next higher object it overlaps.
    Forward,
    /// Below every object of its layer.
    ToBack,
    /// Above every object of its layer.
    ToFront,
}

fn bounds(o: &PlacedObject, assets: &dyn AssetLookup) -> Rect {
    let corners = o.transform.corners(assets.base_size(&o.asset));
    corners
        .iter()
        .skip(1)
        .fold(Rect::spanning(corners[0], corners[0]), |r, &c| {
            Rect::spanning(
                Point::new(r.min.x.min(c.x), r.min.y.min(c.y)),
                Point::new(r.max.x.max(c.x), r.max.y.max(c.y)),
            )
        })
}

fn overlap(a: Rect, b: Rect) -> bool {
    a.min.x < b.max.x && b.min.x < a.max.x && a.min.y < b.max.y && b.min.y < a.max.y
}

/// The index `ids`' object at `from` moves to in `objects` (before its
/// removal), or `None` if it stays.
fn target(
    objects: &[PlacedObject],
    assets: &dyn AssetLookup,
    from: usize,
    how: Arrange,
    moving: &[ObjectId],
) -> Option<usize> {
    let me = &objects[from];
    let same_layer = |o: &&PlacedObject| o.layer == me.layer && !moving.contains(&o.id);
    let mine = bounds(me, assets);
    let indexed = || objects.iter().enumerate().filter(|(_, o)| same_layer(o));
    let to = match how {
        Arrange::Backward => indexed()
            .filter(|&(i, o)| i < from && overlap(mine, bounds(o, assets)))
            .map(|(i, _)| i)
            .next_back()?,
        Arrange::Forward => indexed()
            .find(|&(i, o)| i > from && overlap(mine, bounds(o, assets)))
            .map(|(i, _)| i + 1)?,
        Arrange::ToBack => indexed().map(|(i, _)| i).next().filter(|&i| i < from)?,
        Arrange::ToFront => indexed()
            .map(|(i, _)| i + 1)
            .next_back()
            .filter(|&i| i > from + 1)?,
    };
    Some(to)
}

/// Moves objects `ids` as `how` says, keeping their order among each
/// other. One undo step; returns how many moved.
pub fn arrange(
    editor: &mut SceneEditor,
    assets: &dyn AssetLookup,
    ids: &[ObjectId],
    how: Arrange,
) -> Result<usize, CommandError> {
    let mut objects = editor.scene().objects.clone();
    let mut order: Vec<ObjectId> = ids.to_vec();
    order.sort_by_key(|id| objects.iter().position(|o| o.id == *id));
    // Lower ones first when moving down, upper ones first when moving up,
    // so the moved objects keep their order among each other.
    if matches!(how, Arrange::Forward | Arrange::ToFront) {
        order.reverse();
    }
    let mut commands: Vec<Box<dyn Command>> = Vec::new();
    let mut moved = 0;
    for id in order {
        let Some(from) = objects.iter().position(|o| o.id == id) else {
            return Err(CommandError::UnknownObject(id));
        };
        let others: Vec<ObjectId> = match how {
            // Whole-layer moves pass the other moving objects; steps don't
            // jump over them either.
            Arrange::ToBack | Arrange::ToFront => ids.to_vec(),
            Arrange::Backward | Arrange::Forward => vec![id],
        };
        let Some(to) = target(&objects, assets, from, how, &others) else {
            continue;
        };
        let object = objects.remove(from);
        let at = if to > from { to - 1 } else { to };
        objects.insert(at, object.clone());
        commands.push(Box::new(RemoveObjectCommand { id }));
        commands.push(Box::new(PlaceObjectCommand {
            object,
            at: Some(at),
        }));
        moved += 1;
    }
    if !commands.is_empty() {
        editor.execute(&CompositeCommand {
            label: "arrange objects",
            commands,
        })?;
    }
    Ok(moved)
}

#[cfg(test)]
mod tests {
    use mapsloth_domain::{color::Appearance, geometry::Transform, scene::ContentHash};

    use super::*;
    use crate::{
        document::{Document, new_scene, place_object},
        ports::{NoAssets, SequentialIdGenerator},
    };

    /// Objects placed at `xs` (1 × 1 placeholders), bottom first.
    fn stack(xs: &[f64]) -> (Document, Vec<ObjectId>) {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let layer = doc.object_layer().unwrap();
        let asset = ContentHash::parse(&format!("sha256-{}", "a".repeat(64))).unwrap();
        let placed = xs
            .iter()
            .map(|&x| {
                let t = Transform::at(Point::new(x, 1.0));
                place_object(
                    doc.editor_mut(),
                    &mut ids,
                    layer,
                    asset.clone(),
                    t,
                    Appearance::default(),
                )
                .unwrap()
            })
            .collect();
        (doc, placed)
    }

    fn order(doc: &Document) -> Vec<ObjectId> {
        doc.scene().objects.iter().map(|o| o.id).collect()
    }

    #[test]
    fn one_step_back_passes_the_next_overlapping_object() {
        // Bottom to top: c, far (elsewhere), b, a — front to back a, b, far, c.
        let (mut doc, ids) = stack(&[1.0, 30.0, 1.2, 1.4]);
        let [c, far, b, a] = ids[..] else {
            unreachable!()
        };
        arrange(doc.editor_mut(), &NoAssets, &[a], Arrange::Backward).unwrap();
        assert_eq!(order(&doc), [c, far, a, b], "front to back: b, a, far, c");
        arrange(doc.editor_mut(), &NoAssets, &[a], Arrange::Backward).unwrap();
        assert_eq!(order(&doc), [a, c, far, b], "past c, not just past far");
        assert_eq!(
            arrange(doc.editor_mut(), &NoAssets, &[a], Arrange::Backward).unwrap(),
            0,
            "nothing below overlaps"
        );
        doc.editor_mut().undo().unwrap();
        assert_eq!(order(&doc), [c, far, a, b], "one undo step each");
    }

    #[test]
    fn to_back_and_front_keep_the_order_of_several() {
        let (mut doc, ids) = stack(&[1.0, 1.1, 1.2, 1.3]);
        let [w, x, y, z] = ids[..] else {
            unreachable!()
        };
        arrange(doc.editor_mut(), &NoAssets, &[x, z], Arrange::ToBack).unwrap();
        assert_eq!(order(&doc), [x, z, w, y]);
        arrange(doc.editor_mut(), &NoAssets, &[x, z], Arrange::ToFront).unwrap();
        assert_eq!(order(&doc), [w, y, x, z]);
        arrange(doc.editor_mut(), &NoAssets, &[y], Arrange::Forward).unwrap();
        assert_eq!(order(&doc), [w, x, y, z]);
    }

    #[test]
    fn the_stack_under_a_point_is_topmost_first() {
        let (doc, ids) = stack(&[1.0, 1.2, 30.0]);
        let under = objects_at(doc.scene(), &NoAssets, Point::new(1.1, 1.0));
        assert_eq!(under, [ids[1], ids[0]]);
    }
}
