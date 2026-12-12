//! Use case: prefabs (stamps). Selected objects (and an explicitly selected
//! light) become a small scene around the origin (ADR-0034); stamping places
//! a copy with new ids at a point, optionally rotated. One undo step.

use mapsloth_domain::{
    command::{AddLightCommand, Command, CommandError, CompositeCommand, PlaceObjectCommand},
    geometry::{Point, rotate},
    id::{LayerId, LightId, ObjectId},
    scene::{ContentHash, LayerKind, PlacedObject, Scene},
};

use crate::{
    bake::{BakeOptions, bake_transparent},
    document::new_scene,
    editor::SceneEditor,
    ports::{AssetImages, AssetLookup, DecodedImage, IdGenerator},
    selection::{self, Selection},
};

/// A prefab named `name` from the selected objects and the explicitly
/// chosen `lights` (never ones that merely lie near the objects), centered
/// on the objects. `None` if no object is selected.
pub fn capture(
    scene: &Scene,
    selection: &Selection,
    lights: &[LightId],
    name: &str,
    ids: &mut dyn IdGenerator,
) -> Option<Scene> {
    let objects: Vec<&PlacedObject> = selection
        .ids()
        .iter()
        .filter_map(|id| scene.object(*id))
        .collect();
    if objects.is_empty() {
        return None;
    }
    let center = selection::center(scene, selection);
    let offset = |p: Point| Point::new(p.x - center.x, p.y - center.y);
    let mut prefab = new_scene(ids);
    prefab.name = name.to_string();
    prefab.grid = scene.grid.clone();
    // Keep the draw order of the map.
    let mut ordered = objects;
    ordered.sort_by_key(|o| scene.objects.iter().position(|x| x.id == o.id));
    for o in ordered {
        let kind = scene.layer(o.layer).map_or(LayerKind::Objects, |l| l.kind);
        let Some(layer) = prefab.layers.iter().find(|l| l.kind == kind).map(|l| l.id) else {
            continue;
        };
        let mut copy = o.clone();
        copy.id = ObjectId(ids.next_id());
        copy.layer = layer;
        copy.transform.position = offset(o.transform.position);
        prefab.objects.push(copy);
    }
    for l in scene.level_lights().filter(|l| lights.contains(&l.id)) {
        let mut copy = l.clone();
        copy.id = LightId(ids.next_id());
        copy.position = offset(l.position);
        copy.levels.clear();
        prefab.lights.push(copy);
    }
    Some(prefab)
}

/// Places a copy of `prefab` centered at `at`, turned clockwise by
/// `rotation` degrees, on the current level. Objects go on `target`,
/// or on the first layer of their kind (Overhead, GM, …) if it isn't an
/// object layer's. Returns the new objects.
pub fn stamp(
    editor: &mut SceneEditor,
    target: LayerId,
    ids: &mut dyn IdGenerator,
    prefab: &Scene,
    at: Point,
    rotation: f64,
) -> Result<Vec<ObjectId>, CommandError> {
    let place = |p: Point| {
        let r = rotate(p, rotation);
        Point::new(at.x + r.x, at.y + r.y)
    };
    let scene = editor.scene();
    let mut commands: Vec<Box<dyn Command>> = Vec::new();
    let mut placed = Vec::new();
    for o in &prefab.objects {
        let kind = prefab.layer(o.layer).map_or(LayerKind::Objects, |l| l.kind);
        let layer = if kind == LayerKind::Objects {
            target
        } else {
            scene
                .layers
                .iter()
                .find(|l| l.kind == kind)
                .map_or(target, |l| l.id)
        };
        let mut object = o.clone();
        object.id = ObjectId(ids.next_id());
        object.layer = layer;
        object.transform.position = place(o.transform.position);
        object.transform.rotation = (o.transform.rotation + rotation).rem_euclid(360.0);
        placed.push(object.id);
        commands.push(Box::new(PlaceObjectCommand::on_top(object)));
    }
    for l in &prefab.lights {
        let mut light = l.clone();
        light.id = LightId(ids.next_id());
        light.position = place(l.position);
        light.levels = vec![scene.level.id];
        commands.push(Box::new(AddLightCommand { light, at: None }));
    }
    editor.execute(&CompositeCommand {
        label: "stamp prefab",
        commands,
    })?;
    Ok(placed)
}

/// What a prefab consists of: each asset with how many copies it has, in
/// the order they first appear (for listing them).
pub fn parts(prefab: &Scene) -> Vec<(ContentHash, usize)> {
    let mut out: Vec<(ContentHash, usize)> = Vec::new();
    for o in &prefab.objects {
        match out.iter_mut().find(|(h, _)| *h == o.asset) {
            Some((_, n)) => *n += 1,
            None => out.push((o.asset.clone(), 1)),
        }
    }
    out
}

/// Takes every copy of `asset` out of `prefab` (`None`: its lights).
pub fn remove_part(prefab: &mut Scene, asset: Option<&ContentHash>) {
    match asset {
        Some(asset) => prefab.objects.retain(|o| o.asset != *asset),
        None => prefab.lights.clear(),
    }
}

/// A prefab baked into an image: `origin` is where the prefab's center
/// (the point that goes under the cursor) lies in it, `size` its extent,
/// both in cells.
#[derive(Debug, Clone)]
pub struct Preview {
    /// The baked objects (RGBA, transparent around them).
    pub image: DecodedImage,
    /// The prefab's center in the image, in cells from its top left.
    pub origin: Point,
    /// The image's extent in cells.
    pub size: Point,
}

/// Bakes `prefab` (its objects, transparent around them) at about
/// `side` pixels along its longer side, for previews and thumbnails.
/// `None` if it has no objects or can't be baked.
pub fn preview(
    prefab: &Scene,
    assets: &dyn AssetLookup,
    images: &dyn AssetImages,
    side: f64,
) -> Option<Preview> {
    let mut min = Point::new(f64::INFINITY, f64::INFINITY);
    let mut max = Point::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
    for o in &prefab.objects {
        let base = assets.base_size(&o.asset);
        // The circle around the turned object covers it at any angle.
        let r =
            (base.x * o.transform.scale.x.abs()).hypot(base.y * o.transform.scale.y.abs()) / 2.0;
        let p = o.transform.position;
        min = Point::new(min.x.min(p.x - r), min.y.min(p.y - r));
        max = Point::new(max.x.max(p.x + r), max.y.max(p.y + r));
    }
    if !min.x.is_finite() {
        return None;
    }
    let size = Point::new(max.x - min.x, max.y - min.y);
    let mut view = prefab.clone();
    for o in &mut view.objects {
        o.transform.position = Point::new(
            o.transform.position.x - min.x,
            o.transform.position.y - min.y,
        );
    }
    view.size = size;
    view.terrain = None;
    view.paints.clear();
    let ppc = (side / size.x.max(size.y).max(0.1)).clamp(4.0, 96.0) as u32;
    let options = BakeOptions {
        pixels_per_cell: ppc,
    };
    let baked = bake_transparent(&view, assets, images, options).ok()?;
    Some(Preview {
        image: baked.image,
        origin: Point::new(-min.x, -min.y),
        size,
    })
}

#[cfg(test)]
mod tests {
    use mapsloth_domain::color::Appearance;

    use super::*;
    use crate::{document::Document, lights, ports::SequentialIdGenerator};

    fn asset(c: char) -> ContentHash {
        ContentHash::parse(&format!("sha256-{}", c.to_string().repeat(64))).unwrap()
    }

    fn torch_map() -> (Document, SequentialIdGenerator, Selection) {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let a = doc
            .place_object(
                &mut ids,
                asset('a'),
                Point::new(2.0, 2.0),
                Appearance::default(),
            )
            .unwrap();
        let b = doc
            .place_object(
                &mut ids,
                asset('b'),
                Point::new(4.0, 2.0),
                Appearance::default(),
            )
            .unwrap();
        doc.place_object(
            &mut ids,
            asset('c'),
            Point::new(9.0, 9.0),
            Appearance::default(),
        )
        .unwrap();
        lights::place_light(doc.editor_mut(), &mut ids, Point::new(4.2, 2.0), None).unwrap();
        lights::place_light(doc.editor_mut(), &mut ids, Point::new(7.0, 7.0), None).unwrap();
        let mut selection = Selection::default();
        selection.set([a, b]);
        (doc, ids, selection)
    }

    #[test]
    fn a_prefab_holds_the_selection_and_only_chosen_lights_around_the_origin() {
        let (doc, mut ids, selection) = torch_map();
        let near = capture(doc.scene(), &selection, &[], "Torches", &mut ids).unwrap();
        assert!(
            near.lights.is_empty(),
            "a light lying on an object isn't taken along"
        );
        let torch = doc.scene().lights[0].id;
        let prefab = capture(doc.scene(), &selection, &[torch], "Torches", &mut ids).unwrap();
        assert_eq!(prefab.name, "Torches");
        let positions: Vec<Point> = prefab
            .objects
            .iter()
            .map(|o| o.transform.position)
            .collect();
        assert_eq!(positions, [Point::new(-1.0, 0.0), Point::new(1.0, 0.0)]);
        assert_eq!(prefab.lights.len(), 1, "the chosen light");
        assert!((prefab.lights[0].position.x - 1.2).abs() < 1e-9);
        assert!(capture(doc.scene(), &Selection::default(), &[torch], "x", &mut ids).is_none());
    }

    #[test]
    fn parts_are_listed_by_asset_and_can_be_taken_out() {
        let (doc, mut ids, mut selection) = torch_map();
        let all: Vec<ObjectId> = doc.scene().objects.iter().map(|o| o.id).collect();
        selection.set(all);
        let lights: Vec<LightId> = doc.scene().lights.iter().map(|l| l.id).collect();
        let mut prefab = capture(doc.scene(), &selection, &lights, "All", &mut ids).unwrap();
        assert_eq!(
            parts(&prefab),
            [(asset('a'), 1), (asset('b'), 1), (asset('c'), 1)]
        );
        remove_part(&mut prefab, Some(&asset('b')));
        assert_eq!(parts(&prefab).len(), 2);
        assert!(!prefab.lights.is_empty());
        remove_part(&mut prefab, None);
        assert!(prefab.lights.is_empty());
    }

    #[test]
    fn stamping_places_a_turned_copy_in_one_undo_step() {
        let (mut doc, mut ids, selection) = torch_map();
        let torch = doc.scene().lights[0].id;
        let prefab = capture(doc.scene(), &selection, &[torch], "Torches", &mut ids).unwrap();
        let before = doc.scene().clone();
        let target = doc.object_layer().unwrap();
        let placed = stamp(
            doc.editor_mut(),
            target,
            &mut ids,
            &prefab,
            Point::new(10.0, 10.0),
            90.0,
        )
        .unwrap();
        assert_eq!(placed.len(), 2);
        let first = doc.scene().object(placed[0]).unwrap();
        assert!((first.transform.position.x - 10.0).abs() < 1e-9);
        assert!(
            (first.transform.position.y - 9.0).abs() < 1e-9,
            "turned clockwise"
        );
        assert_eq!(first.transform.rotation, 90.0);
        assert_eq!(doc.scene().lights.len(), 3);
        doc.editor_mut().undo().unwrap();
        assert_eq!(doc.scene(), &before);
    }
}
