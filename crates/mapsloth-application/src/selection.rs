//! Use case: selecting objects and map elements, and editing the selected
//! objects (Select tool). Every edit is one undo step.

use std::{cmp::Reverse, collections::HashSet};

use mapsloth_domain::{
    color::{Appearance, Color},
    command::{
        Command, CommandError, CompositeCommand, PlaceObjectCommand, RemoveObjectCommand,
        SetAppearanceCommand, SetPaintCommand, TransformObjectCommand,
    },
    geometry::{Point, Rect, Transform, rotate},
    id::{DoorId, FillId, LayerId, LightId, NoteId, ObjectId, PathId, PortalId, WallId},
    scene::{ContentHash, PlacedObject, Scene},
    terrain::Paint,
};

use crate::{
    editor::SceneEditor,
    ports::{AssetLookup, IdGenerator},
};

/// A selected map element other than an object. At most one is selected
/// at a time; it can be selected together with objects (Shift).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Element {
    /// A wall.
    Wall(WallId),
    /// A door or window.
    Door(DoorId),
    /// A light.
    Light(LightId),
    /// A keyed note.
    Note(NoteId),
    /// A path.
    Path(PathId),
    /// A floor fill.
    Fill(FillId),
    /// A portal.
    Portal(PortalId),
}

/// The selected objects, in selection order, and the selected element.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selection {
    ids: Vec<ObjectId>,
    element: Option<Element>,
    revision: u64,
}

/// Per element kind: `kind()` (the selected one of that kind), `set_kind`
/// (selects it, or with `None` deselects that kind only) and `take_kind`.
macro_rules! element_accessors {
    ($($variant:ident, $id:ty, $get:ident, $set:ident, $take:ident;)*) => {
        impl Selection {
            $(
                #[doc = concat!("The selected ", stringify!($get), ", if one is selected.")]
                pub fn $get(&self) -> Option<$id> {
                    match self.element {
                        Some(Element::$variant(id)) => Some(id),
                        _ => None,
                    }
                }

                #[doc = concat!("Selects ", stringify!($get), " `id`; `None` deselects the ", stringify!($get), " (if one is selected).")]
                pub fn $set(&mut self, id: Option<$id>) {
                    match id {
                        Some(id) => self.select_element(Element::$variant(id)),
                        None if self.$get().is_some() => self.clear_element(),
                        None => {}
                    }
                }

                #[doc = concat!("Deselects and returns the selected ", stringify!($get), ".")]
                pub fn $take(&mut self) -> Option<$id> {
                    let id = self.$get();
                    self.$set(None);
                    id
                }
            )*
        }
    };
}

element_accessors! {
    Wall, WallId, wall, set_wall, take_wall;
    Door, DoorId, door, set_door, take_door;
    Light, LightId, light, set_light, take_light;
    Note, NoteId, note, set_note, take_note;
    Path, PathId, path, set_path, take_path;
    Fill, FillId, fill, set_fill, take_fill;
    Portal, PortalId, portal, set_portal, take_portal;
}

impl Selection {
    /// The selected element, if any.
    pub fn element(&self) -> Option<Element> {
        self.element
    }

    /// Selects `element` instead of the selected element (objects stay).
    pub fn select_element(&mut self, element: Element) {
        if self.element != Some(element) {
            self.element = Some(element);
            self.revision += 1;
        }
    }

    /// Deselects the selected element (objects stay).
    pub fn clear_element(&mut self) {
        if self.element.take().is_some() {
            self.revision += 1;
        }
    }

    /// Selected ids in selection order.
    pub fn ids(&self) -> &[ObjectId] {
        &self.ids
    }

    /// Whether nothing is selected.
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// Whether `id` is selected.
    pub fn contains(&self, id: ObjectId) -> bool {
        self.ids.contains(&id)
    }

    /// Increases with every change; lets views notice changes cheaply.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Replaces the selection.
    pub fn set(&mut self, ids: impl IntoIterator<Item = ObjectId>) {
        let mut seen = HashSet::new();
        self.ids = ids.into_iter().filter(|id| seen.insert(*id)).collect();
        self.revision += 1;
    }

    /// Adds ids that aren't selected yet.
    pub fn extend(&mut self, ids: impl IntoIterator<Item = ObjectId>) {
        let all: Vec<ObjectId> = self.ids.iter().copied().chain(ids).collect();
        self.set(all);
    }

    /// Selects `id` if it isn't selected, otherwise deselects it.
    pub fn toggle(&mut self, id: ObjectId) {
        match self.ids.iter().position(|i| *i == id) {
            Some(i) => {
                self.ids.remove(i);
            }
            None => self.ids.push(id),
        }
        self.revision += 1;
    }

    /// Deselects everything.
    pub fn clear(&mut self) {
        if !self.ids.is_empty() {
            self.ids.clear();
            self.revision += 1;
        }
    }

    /// Drops ids that no longer exist or are on hidden or locked layers (e.g. after
    /// undo).
    pub fn retain_editable(&mut self, scene: &Scene) {
        let editable: HashSet<ObjectId> = scene.editable_objects().map(|o| o.id).collect();
        let before = self.ids.len();
        self.ids.retain(|id| editable.contains(id));
        if self.ids.len() != before {
            self.revision += 1;
        }
    }
}

/// The topmost object at world position `p`. Like everything here that
/// finds objects, it passes over hidden and locked layers.
pub fn hit_test(scene: &Scene, assets: &dyn AssetLookup, p: Point) -> Option<ObjectId> {
    scene
        .editable_objects()
        .filter(|o| o.covers(assets.base_size(&o.asset), p))
        .last()
        .map(|o| o.id)
}

/// Objects whose center lies in `rect`, bottom to top.
pub fn objects_in(scene: &Scene, rect: Rect) -> Vec<ObjectId> {
    scene
        .editable_objects()
        .filter(|o| rect.contains(o.transform.position))
        .map(|o| o.id)
        .collect()
}

/// All objects, bottom to top.
pub fn all_editable(scene: &Scene) -> Vec<ObjectId> {
    scene.editable_objects().map(|o| o.id).collect()
}

/// Objects on layer `layer`, bottom to top.
pub fn on_layer(scene: &Scene, layer: LayerId) -> Vec<ObjectId> {
    scene
        .editable_objects()
        .filter(|o| o.layer == layer)
        .map(|o| o.id)
        .collect()
}

/// Objects showing an asset one of the selected objects shows,
/// bottom to top (the selected ones among them).
pub fn same_assets(scene: &Scene, selection: &Selection) -> Vec<ObjectId> {
    let assets: HashSet<&ContentHash> = scene
        .objects
        .iter()
        .filter(|o| selection.contains(o.id))
        .map(|o| &o.asset)
        .collect();
    scene
        .editable_objects()
        .filter(|o| assets.contains(&o.asset))
        .map(|o| o.id)
        .collect()
}

/// Objects that aren't selected, bottom to top.
pub fn inverted(scene: &Scene, selection: &Selection) -> Vec<ObjectId> {
    scene
        .editable_objects()
        .filter(|o| !selection.contains(o.id))
        .map(|o| o.id)
        .collect()
}

fn run(
    editor: &mut SceneEditor,
    label: &'static str,
    commands: Vec<Box<dyn Command>>,
) -> Result<(), CommandError> {
    if commands.is_empty() {
        return Ok(());
    }
    editor.execute(&CompositeCommand { label, commands })
}

/// Moves the selected objects by `delta` grid units.
pub fn move_selection(
    editor: &mut SceneEditor,
    selection: &Selection,
    delta: Point,
) -> Result<(), CommandError> {
    let commands = transforms(editor.scene(), selection, |t| {
        t.position = Point::new(t.position.x + delta.x, t.position.y + delta.y);
    });
    run(editor, "move objects", commands)
}

/// Rotates the selected objects clockwise by `degrees`: a single object
/// around its center, several objects around their common center.
pub fn rotate_selection(
    editor: &mut SceneEditor,
    selection: &Selection,
    degrees: f64,
) -> Result<(), CommandError> {
    let pivot = center(editor.scene(), selection);
    let commands = transforms(editor.scene(), selection, |t| {
        let offset = rotate(
            Point::new(t.position.x - pivot.x, t.position.y - pivot.y),
            degrees,
        );
        t.position = Point::new(pivot.x + offset.x, pivot.y + offset.y);
        t.rotation = (t.rotation + degrees).rem_euclid(360.0);
    });
    run(editor, "rotate objects", commands)
}

/// Scales each selected object by `factor` around its own center.
pub fn scale_selection(
    editor: &mut SceneEditor,
    selection: &Selection,
    factor: f64,
) -> Result<(), CommandError> {
    let commands = transforms(editor.scene(), selection, |t| {
        t.scale = Point::new(
            (t.scale.x * factor).clamp(0.05, 50.0),
            (t.scale.y * factor).clamp(0.05, 50.0),
        );
    });
    run(editor, "scale objects", commands)
}

/// The selected objects' transforms, e.g. at the start of a handle drag.
pub fn transforms_of(scene: &Scene, selection: &Selection) -> Vec<(ObjectId, Transform)> {
    selection
        .ids()
        .iter()
        .filter_map(|id| scene.object(*id))
        .map(|o| (o.id, o.transform))
        .collect()
}

/// `originals` scaled by `factor` (x, y) away from `anchor`: positions
/// move, and each object's own scale grows along the axes closest to x and
/// y (a non-uniform scale of a rotated object stays a rectangle).
pub fn scaled(
    originals: &[(ObjectId, Transform)],
    anchor: Point,
    factor: Point,
) -> Vec<(ObjectId, Transform)> {
    originals
        .iter()
        .map(|&(id, mut t)| {
            t.position = Point::new(
                anchor.x + (t.position.x - anchor.x) * factor.x,
                anchor.y + (t.position.y - anchor.y) * factor.y,
            );
            let (sin, cos) = t.rotation.to_radians().sin_cos();
            let (fx, fy) = if sin.abs() > cos.abs() {
                (factor.y, factor.x)
            } else {
                (factor.x, factor.y)
            };
            t.scale = Point::new(
                (t.scale.x * fx).clamp(0.05, 50.0),
                (t.scale.y * fy).clamp(0.05, 50.0),
            );
            (id, t)
        })
        .collect()
}

/// `originals` rotated clockwise by `degrees` around `pivot`.
pub fn rotated(
    originals: &[(ObjectId, Transform)],
    pivot: Point,
    degrees: f64,
) -> Vec<(ObjectId, Transform)> {
    originals
        .iter()
        .map(|&(id, mut t)| {
            let offset = rotate(
                Point::new(t.position.x - pivot.x, t.position.y - pivot.y),
                degrees,
            );
            t.position = Point::new(pivot.x + offset.x, pivot.y + offset.y);
            t.rotation = (t.rotation + degrees).rem_euclid(360.0);
            (id, t)
        })
        .collect()
}

/// Sets the given transforms as one step (within a transaction: part of it).
pub fn set_transforms(
    editor: &mut SceneEditor,
    label: &'static str,
    transforms: Vec<(ObjectId, Transform)>,
) -> Result<(), CommandError> {
    let commands = transforms
        .into_iter()
        .filter(|(id, t)| {
            editor
                .scene()
                .object(*id)
                .is_some_and(|o| o.transform != *t)
        })
        .map(|(id, transform)| {
            Box::new(TransformObjectCommand { id, transform }) as Box<dyn Command>
        })
        .collect();
    run(editor, label, commands)
}

/// The colour an object takes from the palette: the mask colour of a
/// colorable asset, the tint of a tintable texture; `None` if its asset
/// takes no colour.
fn palette_color(o: &PlacedObject, assets: &dyn AssetLookup) -> Option<Option<Color>> {
    if assets.colorable(&o.asset) {
        Some(o.appearance.mask_color)
    } else if assets.tintable(&o.asset) {
        Some(o.appearance.tint)
    } else {
        None
    }
}

/// The colour of the selected objects that take one from the palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionColor {
    /// No selected object takes a colour.
    Nothing,
    /// They have different colours.
    Mixed,
    /// All have this one (`None`: the assets' own colours).
    One(Option<Color>),
}

/// What [`recolor_selection`] would change, and how it looks now.
pub fn selection_color(
    scene: &Scene,
    selection: &Selection,
    assets: &dyn AssetLookup,
) -> SelectionColor {
    let objects = selection.ids().iter().filter_map(|id| scene.object(*id));
    colors_of(objects, assets)
}

/// The colour of those of `objects` that take one from the palette.
pub fn colors_of<'a>(
    objects: impl Iterator<Item = &'a PlacedObject>,
    assets: &dyn AssetLookup,
) -> SelectionColor {
    let mut colors = objects.filter_map(|o| palette_color(o, assets));
    match colors.next() {
        None => SelectionColor::Nothing,
        Some(first) if colors.all(|c| c == first) => SelectionColor::One(first),
        Some(_) => SelectionColor::Mixed,
    }
}

/// The asset all selected objects show, if they show one and the same
/// (one object, or copies of one asset); `None` for none or mixed.
pub fn selection_asset(scene: &Scene, selection: &Selection) -> Option<ContentHash> {
    let mut assets = selection
        .ids()
        .iter()
        .filter_map(|id| scene.object(*id))
        .map(|o| &o.asset);
    let first = assets.next()?;
    assets.all(|a| a == first).then(|| first.clone())
}

/// Sets the colour of the selected objects that take one: the mask colour
/// of colorable ones, the tint of tintable textures (`None` = the asset's
/// own colours). Returns how many objects were recolored.
pub fn recolor_selection(
    editor: &mut SceneEditor,
    selection: &Selection,
    assets: &dyn AssetLookup,
    color: Option<Color>,
) -> Result<usize, CommandError> {
    let commands: Vec<Box<dyn Command>> = selection
        .ids()
        .iter()
        .filter_map(|id| editor.scene().object(*id))
        .filter(|o| palette_color(o, assets).is_some_and(|c| c != color))
        .map(|o| {
            let appearance = if assets.colorable(&o.asset) {
                Appearance {
                    mask_color: color,
                    ..o.appearance
                }
            } else {
                Appearance {
                    tint: color,
                    ..o.appearance
                }
            };
            Box::new(SetAppearanceCommand {
                id: o.id,
                appearance,
            }) as Box<dyn Command>
        })
        .collect();
    let n = commands.len();
    run(editor, "recolor objects", commands)?;
    Ok(n)
}

/// Removes the selected objects (one undo step) and clears the selection.
pub fn delete_selection(
    editor: &mut SceneEditor,
    selection: &mut Selection,
) -> Result<(), CommandError> {
    let scene = editor.scene();
    let mut indexed: Vec<(usize, ObjectId)> = selection
        .ids()
        .iter()
        .filter_map(|id| scene.object_index(*id).map(|i| (i, *id)))
        .collect();
    // Highest index first, so undo can reinsert each one at its old position.
    indexed.sort_by_key(|&(index, _)| Reverse(index));
    let gone: HashSet<ObjectId> = indexed.iter().map(|(_, id)| *id).collect();
    // Paint sheets lying on a deleted object move down to the next object
    // below it that stays (ADR-0056).
    let mut commands: Vec<Box<dyn Command>> = scene
        .paints
        .iter()
        .filter(|p| p.above.is_some_and(|a| gone.contains(&a)))
        .map(|p| {
            let below = scene
                .objects
                .iter()
                .filter(|o| o.layer == p.layer)
                .take_while(|o| Some(o.id) != p.above)
                .filter(|o| !gone.contains(&o.id))
                .last()
                .map(|o| o.id);
            Box::new(SetPaintCommand {
                id: p.id,
                paint: Some(Paint {
                    above: below,
                    ..p.clone()
                }),
                at: None,
            }) as Box<dyn Command>
        })
        .collect();
    commands.extend(
        indexed
            .into_iter()
            .map(|(_, id)| Box::new(RemoveObjectCommand { id }) as Box<dyn Command>),
    );
    run(editor, "delete objects", commands)?;
    selection.clear();
    Ok(())
}

/// Copies objects `objects` moved by `offset`, each on its object's layer
/// and right above the topmost original (keeping their order among
/// themselves). One undo step; returns the copies' ids in that order.
pub fn duplicate(
    editor: &mut SceneEditor,
    ids: &mut dyn IdGenerator,
    objects: &[ObjectId],
    offset: Point,
) -> Result<Vec<ObjectId>, CommandError> {
    let scene = editor.scene();
    let mut originals: Vec<(usize, &PlacedObject)> = objects
        .iter()
        .map(|id| {
            scene
                .object_index(*id)
                .and_then(|i| scene.objects.get(i).map(|o| (i, o)))
                .ok_or(CommandError::UnknownObject(*id))
        })
        .collect::<Result<_, _>>()?;
    originals.sort_by_key(|(i, _)| *i);
    originals.dedup_by_key(|(i, _)| *i);
    let above = originals.last().map_or(0, |(i, _)| i + 1);
    let mut copies = Vec::with_capacity(originals.len());
    let commands: Vec<Box<dyn Command>> = originals
        .iter()
        .enumerate()
        .map(|(n, (_, o))| {
            let mut copy = (*o).clone();
            copy.id = ObjectId(ids.next_id());
            copy.transform.position = Point::new(
                o.transform.position.x + offset.x,
                o.transform.position.y + offset.y,
            );
            copies.push(copy.id);
            Box::new(PlaceObjectCommand {
                object: copy,
                at: Some(above + n),
            }) as Box<dyn Command>
        })
        .collect();
    run(editor, "duplicate objects", commands)?;
    Ok(copies)
}

/// Center of the selected objects' positions (bounding box of the centers).
pub fn center(scene: &Scene, selection: &Selection) -> Point {
    let positions: Vec<Point> = selection
        .ids()
        .iter()
        .filter_map(|id| scene.object(*id))
        .map(|o| o.transform.position)
        .collect();
    if positions.is_empty() {
        return Point::default();
    }
    let (mut min, mut max) = (positions[0], positions[0]);
    for p in &positions {
        min = Point::new(min.x.min(p.x), min.y.min(p.y));
        max = Point::new(max.x.max(p.x), max.y.max(p.y));
    }
    Point::new((min.x + max.x) / 2.0, (min.y + max.y) / 2.0)
}

fn transforms(
    scene: &Scene,
    selection: &Selection,
    change: impl Fn(&mut Transform),
) -> Vec<Box<dyn Command>> {
    selection
        .ids()
        .iter()
        .filter_map(|id| scene.object(*id))
        .map(|o| {
            let mut transform = o.transform;
            change(&mut transform);
            Box::new(TransformObjectCommand {
                id: o.id,
                transform,
            }) as Box<dyn Command>
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use mapsloth_domain::{
        command::PlaceObjectCommand,
        id::{LayerId, SceneId},
        scene::{ContentHash, Grid, Layer, LayerKind, PlacedObject},
    };

    use std::sync::Arc;

    use super::*;
    use crate::ports::{DecodedImage, NoAssets, SequentialIdGenerator};

    const OBJECTS: LayerId = LayerId(1);
    const OVERHEAD: LayerId = LayerId(2);

    fn editor_with(objects: &[(u128, LayerId, f64, f64)]) -> SceneEditor {
        let scene = Scene::new(
            SceneId(1),
            "t",
            Grid::default(),
            Point::new(20.0, 20.0),
            vec![
                Layer::new(OBJECTS, "Objects", LayerKind::Objects),
                Layer::new(OVERHEAD, "Overhead", LayerKind::Overhead),
            ],
        );
        let mut editor = SceneEditor::new(scene);
        for &(id, layer, x, y) in objects {
            let object = PlacedObject {
                id: ObjectId(id),
                layer,
                asset: ContentHash::parse(&format!("sha256-{:064x}", id)).unwrap(),
                transform: Transform::at(Point::new(x, y)),
                appearance: Default::default(),
                clip: None,
                opaque: Default::default(),
            };
            editor.execute(&PlaceObjectCommand::on_top(object)).unwrap();
        }
        editor
    }

    #[test]
    fn objects_are_picked_by_layer_by_asset_and_inverted() {
        // Objects 1–3 on Objects, 4 on Overhead; 1 and 4 share an asset.
        let mut editor = editor_with(&[]);
        for (id, layer, asset) in [
            (1, OBJECTS, 1),
            (2, OBJECTS, 2),
            (3, OBJECTS, 3),
            (4, OVERHEAD, 1),
        ] {
            let object = PlacedObject {
                id: ObjectId(id),
                layer,
                asset: ContentHash::parse(&format!("sha256-{asset:064x}")).unwrap(),
                transform: Transform::at(Point::new(1.0, 1.0)),
                appearance: Default::default(),
                clip: None,
                opaque: Default::default(),
            };
            editor.execute(&PlaceObjectCommand::on_top(object)).unwrap();
        }
        let scene = editor.scene();
        let ids = |v: &[u128]| v.iter().map(|&i| ObjectId(i)).collect::<Vec<_>>();
        assert_eq!(on_layer(scene, OBJECTS), ids(&[1, 2, 3]));
        assert_eq!(on_layer(scene, OVERHEAD), ids(&[4]));
        let picked = selected(&[1]);
        assert_eq!(same_assets(scene, &picked), ids(&[1, 4]));
        assert_eq!(inverted(scene, &picked), ids(&[2, 3, 4]));
        assert!(same_assets(scene, &Selection::default()).is_empty());
        // One asset for the inspector's File row: one object or copies.
        let asset = |n: u128| Some(ContentHash::parse(&format!("sha256-{n:064x}")).unwrap());
        assert_eq!(selection_asset(scene, &selected(&[1])), asset(1));
        assert_eq!(selection_asset(scene, &selected(&[1, 4])), asset(1));
        assert_eq!(selection_asset(scene, &selected(&[1, 2])), None);
        assert_eq!(selection_asset(scene, &Selection::default()), None);
    }

    #[test]
    fn one_element_at_a_time_next_to_the_objects() {
        let mut s = selected(&[1, 2]);
        s.set_light(Some(LightId(7)));
        assert_eq!(s.light(), Some(LightId(7)));
        s.set_door(Some(DoorId(3)));
        assert_eq!((s.light(), s.door()), (None, Some(DoorId(3))));
        assert_eq!(s.ids(), &[ObjectId(1), ObjectId(2)]);
    }

    #[test]
    fn deselecting_a_kind_keeps_another_kinds_element() {
        let mut s = Selection::default();
        s.set_path(Some(PathId(4)));
        s.set_fill(None);
        assert_eq!(s.path(), Some(PathId(4)));
        assert_eq!(s.take_path(), Some(PathId(4)));
        assert_eq!(s.element(), None);
    }

    #[test]
    fn element_changes_bump_the_revision() {
        let mut s = Selection::default();
        let before = s.revision();
        s.set_note(Some(NoteId(1)));
        s.set_note(Some(NoteId(1)));
        assert_eq!(s.revision(), before + 1);
        s.clear_element();
        assert_eq!(s.revision(), before + 2);
    }

    fn selected(ids: &[u128]) -> Selection {
        let mut s = Selection::default();
        s.set(ids.iter().map(|i| ObjectId(*i)));
        s
    }

    fn pos(editor: &SceneEditor, id: u128) -> Point {
        editor
            .scene()
            .object(ObjectId(id))
            .unwrap()
            .transform
            .position
    }

    #[test]
    fn scaling_moves_positions_away_from_the_anchor() {
        let mut rotated_90 = Transform::at(Point::new(4.0, 2.0));
        rotated_90.rotation = 90.0;
        let originals = [
            (ObjectId(1), Transform::at(Point::new(2.0, 2.0))),
            (ObjectId(2), rotated_90),
        ];
        let out = scaled(&originals, Point::new(0.0, 0.0), Point::new(2.0, 1.0));
        assert_eq!(out[0].1.position, Point::new(4.0, 2.0));
        assert_eq!(out[0].1.scale, Point::new(2.0, 1.0));
        assert_eq!(
            out[1].1.scale,
            Point::new(1.0, 2.0),
            "local axes swap at 90°"
        );
    }

    #[test]
    fn rotating_turns_around_the_pivot() {
        let originals = [(ObjectId(1), Transform::at(Point::new(1.0, 0.0)))];
        let out = rotated(&originals, Point::new(0.0, 0.0), 90.0);
        assert!((out[0].1.position.x).abs() < 1e-9 && (out[0].1.position.y - 1.0).abs() < 1e-9);
        assert_eq!(out[0].1.rotation, 90.0);
    }

    #[test]
    fn hit_test_finds_the_topmost_visible_object() {
        let mut editor = editor_with(&[
            (1, OVERHEAD, 5.0, 5.0),
            (2, OBJECTS, 5.2, 5.0),
            (3, OBJECTS, 5.1, 5.0),
        ]);
        assert_eq!(
            hit_test(editor.scene(), &NoAssets, Point::new(5.1, 5.0)),
            Some(ObjectId(1)),
            "overhead layer is on top"
        );
        let mut scene = editor.scene().clone();
        scene.layers[1].visible = false;
        assert_eq!(
            hit_test(&scene, &NoAssets, Point::new(5.1, 5.0)),
            Some(ObjectId(3)),
            "hidden layers aren't hit"
        );
        assert_eq!(hit_test(&scene, &NoAssets, Point::new(15.0, 15.0)), None);
        editor
            .execute(&RemoveObjectCommand { id: ObjectId(1) })
            .unwrap();
        assert_eq!(
            hit_test(editor.scene(), &NoAssets, Point::new(5.1, 5.0)),
            Some(ObjectId(3))
        );
    }

    #[test]
    fn box_select_by_center() {
        let editor = editor_with(&[
            (1, OBJECTS, 1.0, 1.0),
            (2, OBJECTS, 4.0, 4.0),
            (3, OBJECTS, 9.0, 1.0),
        ]);
        let rect = Rect::spanning(Point::new(5.0, 5.0), Point::new(0.0, 0.0));
        assert_eq!(objects_in(editor.scene(), rect), [ObjectId(1), ObjectId(2)]);
    }

    #[test]
    fn selection_set_toggle_and_retain() {
        let mut editor = editor_with(&[(1, OBJECTS, 1.0, 1.0), (2, OBJECTS, 2.0, 2.0)]);
        let mut s = selected(&[1, 1, 2]);
        assert_eq!(
            s.ids(),
            [ObjectId(1), ObjectId(2)],
            "duplicates are dropped"
        );
        s.toggle(ObjectId(1));
        assert_eq!(s.ids(), [ObjectId(2)]);
        let rev = s.revision();
        editor
            .execute(&RemoveObjectCommand { id: ObjectId(2) })
            .unwrap();
        s.retain_editable(editor.scene());
        assert!(s.is_empty());
        assert!(s.revision() > rev);
    }

    #[test]
    fn move_rotate_scale_are_single_undo_steps() {
        let mut editor = editor_with(&[(1, OBJECTS, 2.0, 2.0), (2, OBJECTS, 4.0, 2.0)]);
        let start = editor.scene().clone();
        let s = selected(&[1, 2]);

        move_selection(&mut editor, &s, Point::new(1.0, 0.5)).unwrap();
        assert_eq!(pos(&editor, 1), Point::new(3.0, 2.5));
        assert_eq!(editor.undo_label(), Some("move objects"));

        rotate_selection(&mut editor, &s, 90.0).unwrap();
        let (a, b) = (pos(&editor, 1), pos(&editor, 2));
        assert!(
            (a.x - 4.0).abs() < 1e-9 && (a.y - 1.5).abs() < 1e-9,
            "rotated around the common center: {a:?}"
        );
        assert!(
            (b.x - 4.0).abs() < 1e-9 && (b.y - 3.5).abs() < 1e-9,
            "{b:?}"
        );
        assert_eq!(
            editor
                .scene()
                .object(ObjectId(1))
                .unwrap()
                .transform
                .rotation,
            90.0
        );

        scale_selection(&mut editor, &s, 2.0).unwrap();
        assert_eq!(
            editor.scene().object(ObjectId(2)).unwrap().transform.scale,
            Point::new(2.0, 2.0)
        );

        for _ in 0..3 {
            editor.undo().unwrap();
        }
        assert_eq!(editor.scene(), &start, "three edits, three undo steps");
    }

    #[test]
    fn delete_is_one_step_and_undo_restores_draw_order() {
        let mut editor = editor_with(&[
            (1, OBJECTS, 1.0, 1.0),
            (2, OBJECTS, 2.0, 2.0),
            (3, OBJECTS, 3.0, 3.0),
        ]);
        let start = editor.scene().clone();
        let mut s = selected(&[1, 3]);
        delete_selection(&mut editor, &mut s).unwrap();
        assert_eq!(
            editor
                .scene()
                .objects
                .iter()
                .map(|o| o.id.0)
                .collect::<Vec<_>>(),
            [2]
        );
        assert!(s.is_empty());
        editor.undo().unwrap();
        assert_eq!(editor.scene(), &start);
    }

    /// Asset of object 2 is colorable.
    struct OneColorable;
    impl AssetLookup for OneColorable {
        fn base_size(&self, _: &ContentHash) -> Point {
            Point::new(1.0, 1.0)
        }
        fn texture(&self, _: &ContentHash) -> Option<Arc<DecodedImage>> {
            None
        }
        fn colorable(&self, h: &ContentHash) -> bool {
            *h == ContentHash::parse(&format!("sha256-{:064x}", 2)).unwrap()
        }
        // Asset 3 is a texture to tint.
        fn tintable(&self, h: &ContentHash) -> bool {
            *h == ContentHash::parse(&format!("sha256-{:064x}", 3)).unwrap()
        }
    }

    #[test]
    fn tintable_textures_take_the_colour_as_their_tint() {
        let mut editor = editor_with(&[
            (1, OBJECTS, 1.0, 1.0),
            (2, OBJECTS, 2.0, 2.0),
            (3, OBJECTS, 3.0, 3.0),
        ]);
        let all = selected(&[1, 2, 3]);
        let scene = |e: &SceneEditor| e.scene().clone();
        assert_eq!(
            selection_color(&scene(&editor), &selected(&[1]), &OneColorable),
            SelectionColor::Nothing
        );
        assert_eq!(
            selection_color(&scene(&editor), &all, &OneColorable),
            SelectionColor::One(None),
            "own colours"
        );
        let blue = Some(Color::rgb(0, 0, 255));
        assert_eq!(
            recolor_selection(&mut editor, &all, &OneColorable, blue).unwrap(),
            2
        );
        let o = |e: &SceneEditor, n| e.scene().object(ObjectId(n)).unwrap().appearance;
        assert_eq!((o(&editor, 2).mask_color, o(&editor, 2).tint), (blue, None));
        assert_eq!((o(&editor, 3).mask_color, o(&editor, 3).tint), (None, blue));
        assert_eq!(
            selection_color(&scene(&editor), &all, &OneColorable),
            SelectionColor::One(blue)
        );
        recolor_selection(&mut editor, &selected(&[3]), &OneColorable, None).unwrap();
        assert_eq!(
            selection_color(&scene(&editor), &all, &OneColorable),
            SelectionColor::Mixed
        );
    }

    #[test]
    fn recolor_touches_only_colorable_objects_in_one_step() {
        let mut editor = editor_with(&[(1, OBJECTS, 1.0, 1.0), (2, OBJECTS, 2.0, 2.0)]);
        let start = editor.scene().clone();
        let green = Some(Color::rgb(0x3a, 0x5f, 0x2b));
        let n = recolor_selection(&mut editor, &selected(&[1, 2]), &OneColorable, green).unwrap();
        assert_eq!(n, 1);
        assert_eq!(
            editor
                .scene()
                .object(ObjectId(2))
                .unwrap()
                .appearance
                .mask_color,
            green
        );
        assert_eq!(
            editor
                .scene()
                .object(ObjectId(1))
                .unwrap()
                .appearance
                .mask_color,
            None
        );
        assert_eq!(editor.undo_label(), Some("recolor objects"));
        editor.undo().unwrap();
        assert_eq!(editor.scene(), &start);
    }

    #[test]
    fn duplicates_keep_their_layers_and_lie_right_above_the_originals() {
        let mut editor = editor_with(&[
            (1, OBJECTS, 1.0, 1.0),
            (2, OVERHEAD, 2.0, 1.0),
            (3, OBJECTS, 3.0, 1.0),
        ]);
        let mut ids = SequentialIdGenerator::default();
        // Past the ids the objects above use.
        for _ in 0..10 {
            ids.next_id();
        }
        let copies = duplicate(
            &mut editor,
            &mut ids,
            &[ObjectId(2), ObjectId(1)],
            Point::new(0.0, 2.0),
        )
        .unwrap();
        let scene = editor.scene();
        let order: Vec<ObjectId> = scene.objects.iter().map(|o| o.id).collect();
        assert_eq!(order[..2], [ObjectId(1), ObjectId(2)]);
        assert_eq!(order[2..4], copies[..], "right above the topmost original");
        let copy = scene.object(copies[1]).unwrap();
        assert_eq!(
            (copy.layer, copy.transform.position),
            (OVERHEAD, Point::new(2.0, 3.0))
        );
        assert!(editor.undo().unwrap());
        assert_eq!(editor.scene().objects.len(), 3, "one undo step");
    }

    #[test]
    fn empty_selection_does_nothing() {
        let mut editor = editor_with(&[(1, OBJECTS, 1.0, 1.0)]);
        move_selection(&mut editor, &Selection::default(), Point::new(1.0, 1.0)).unwrap();
        assert_eq!(editor.undo_label(), Some("place object"));
    }
}
