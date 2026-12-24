//! Scenarios of levels and layers.

use mapsloth_application::terrain;
use mapsloth_domain::{
    color::Appearance,
    command::AddPathCommand,
    geometry::Point,
    id::{ObjectId, PathId},
    opaque::Opaque,
    path::Path,
    scene::{ContentHash, LayerKind},
    terrain::Surface,
};

use crate::{Answer, Event, Intent, LAYER_KINDS, tests::Fixture};

fn status(f: &mut Fixture) -> String {
    f.session.take_status().unwrap_or_default()
}

fn place(f: &mut Fixture) -> ObjectId {
    let asset = ContentHash::parse(&format!("sha256-{}", "a".repeat(64))).unwrap();
    f.session
        .document_mut()
        .place_object(
            &mut f.ids,
            asset,
            Point::new(2.0, 2.0),
            Appearance::default(),
        )
        .unwrap()
}

fn layer_names(f: &Fixture) -> Vec<String> {
    f.session.layer_rows().into_iter().map(|l| l.name).collect()
}

#[test]
fn the_layer_list_shows_the_top_layer_first_and_where_objects_go() {
    let mut f = Fixture::new();
    place(&mut f);
    let rows = f.session.layer_rows();
    assert_eq!(layer_names(&f), ["GM", "Overhead", "Objects", "Floor"]);
    let objects = &rows[2];
    assert!(objects.target);
    assert_eq!(objects.count, "1 object");
    assert_eq!(rows[3].role, "floors and terrain");
    assert_eq!(rows[0].tiles, "hidden tiles");
    let target = f.session.target_layer().unwrap();
    assert_eq!(target.name, "Objects");
    assert_eq!(LAYER_KINDS[target.kind], LayerKind::Objects);
    assert!(f.session.can_remove_layer());
}

#[test]
fn a_new_layer_goes_above_the_target_and_takes_new_objects() {
    let mut f = Fixture::new();
    f.send(Intent::AddLayer);
    assert_eq!(
        status(&mut f),
        "Added Layer 5 – new objects go on it; rename it below"
    );
    assert_eq!(
        layer_names(&f),
        ["GM", "Overhead", "Layer 5", "Objects", "Floor"]
    );
    f.send(Intent::RenameLayer("  Props ".into()));
    assert_eq!(f.session.target_layer().unwrap().name, "Props");
    f.send(Intent::RenameLayer("   ".into()));
    assert_eq!(
        f.session.target_layer().unwrap().name,
        "Props",
        "no empty name"
    );
    f.send(Intent::MoveLayer(1));
    assert_eq!(status(&mut f), "Props moved up");
    f.send(Intent::MoveLayer(1));
    f.send(Intent::MoveLayer(1));
    assert_eq!(status(&mut f), "Props is already at the top");
    f.send(Intent::RemoveLayer);
    assert!(status(&mut f).starts_with("Removed Props; its content is on "));
    assert_eq!(layer_names(&f).len(), 4);
}

#[test]
fn hiding_a_layer_drops_its_objects_from_the_selection() {
    let mut f = Fixture::new();
    let id = place(&mut f);
    f.session.selection_mut().set([id]);
    let objects = f.session.layer_rows()[2].id;
    f.send(Intent::ToggleLayerVisible(objects));
    assert_eq!(status(&mut f), "Objects hidden");
    assert!(!f.session.layer_rows()[2].visible);
    assert!(f.session.selection().is_empty());
    f.send(Intent::ToggleLayerVisible(objects));
    assert_eq!(status(&mut f), "Objects shown");
}

#[test]
fn what_is_on_a_locked_layer_can_t_be_picked_or_changed() {
    let mut f = Fixture::new();
    let id = place(&mut f);
    f.session.selection_mut().set([id]);
    let objects = f.session.layer_rows()[2].id;
    f.send(Intent::ToggleLayerLocked(objects));
    assert_eq!(
        status(&mut f),
        "Objects locked: what is on it stays as it is"
    );
    let row = &f.session.layer_rows()[2];
    assert!(row.locked && row.visible);
    assert!(f.session.selection().is_empty());
    f.send(Intent::SelectAll);
    assert!(f.session.selection().is_empty());
    assert!(!f.session.can_remove_layer(), "it is the target layer");
    f.send(Intent::RemoveLayer);
    assert_eq!(
        status(&mut f),
        "Could not remove the layer: the layer Objects is locked"
    );
    // Undo goes back through the locking, then the placing.
    f.send(Intent::Undo);
    assert!(!f.session.layer_rows()[2].locked);
    f.send(Intent::Undo);
    assert!(f.session.document().scene().object(id).is_none());
    f.send(Intent::Redo);
    f.send(Intent::Redo);
    assert!(f.session.layer_rows()[2].locked);
    f.send(Intent::ToggleLayerLocked(objects));
    assert_eq!(status(&mut f), "Objects unlocked");
    f.send(Intent::SelectAll);
    assert_eq!(f.session.selection().ids(), [id]);
}

#[test]
fn the_target_layer_s_role_tiles_and_opacity_change() {
    let mut f = Fixture::new();
    f.send(Intent::SetLayerTiles(true));
    assert_eq!(
        status(&mut f),
        "Objects: its objects go to Foundry as tiles"
    );
    assert!(f.session.target_layer().unwrap().tiles);
    f.send(Intent::SetLayerOpacity(0.5));
    assert_eq!(f.session.target_layer().unwrap().opacity, 0.5);
    f.send(Intent::SetLayerKind(LayerKind::Overhead));
    let target = f.session.target_layer().unwrap();
    assert!(!target.tiles_possible, "Overhead layers aren't tiles");
    assert!(!target.tiles);
    f.send(Intent::Undo);
    f.send(Intent::Undo);
    f.send(Intent::Undo);
    assert!(
        !f.session.target_layer().unwrap().tiles,
        "one undo step each"
    );
}

#[test]
fn the_selection_moves_onto_the_target_layer() {
    let mut f = Fixture::new();
    f.send(Intent::MoveSelectionToLayer);
    assert_eq!(status(&mut f), "Select objects, a floor or a path first");
    let id = place(&mut f);
    f.session.selection_mut().set([id]);
    f.send(Intent::MoveSelectionToLayer);
    assert_eq!(status(&mut f), "Already on Objects");
    let overhead = f.session.layer_rows()[1].id;
    f.send(Intent::TargetLayer(overhead));
    assert_eq!(status(&mut f), "New objects go on Overhead");
    f.send(Intent::MoveSelectionToLayer);
    assert_eq!(status(&mut f), "Moved 1 to Overhead");
    assert_eq!(f.session.layer_rows()[1].count, "1 object");
    let road = Path {
        id: PathId(77),
        layer: None,
        points: vec![Point::new(1.0, 1.0), Point::new(5.0, 1.0)],
        width: 1.0,
        texture: ContentHash::parse(&format!("sha256-{}", "7".repeat(64))).unwrap(),
        closed: false,
        smooth: true,
        fade: 0.3,
        opaque: Opaque::default(),
    };
    let add = AddPathCommand {
        path: road,
        at: None,
    };
    f.session.document_mut().editor_mut().execute(&add).unwrap();
    f.session.selection_mut().set_path(Some(PathId(77)));
    f.send(Intent::MoveSelectionToLayer);
    assert_eq!(status(&mut f), "Moved 1 to Overhead");
    assert_eq!(f.session.layer_rows()[1].count, "1 object · 1 path");
    f.send(Intent::ToggleLayerLocked(overhead));
    assert_eq!(f.session.selection().path(), None, "locked: let go");
}

#[test]
fn levels_are_added_above_and_below_and_switching_forgets_the_selection() {
    let mut f = Fixture::new();
    f.send(Intent::AddLevel { below: false });
    assert_eq!(
        status(&mut f),
        "Added Level 2 above – walls and lights stay on their own levels"
    );
    f.send(Intent::AddLevel { below: true });
    let rows = f.session.level_rows();
    let names: Vec<&str> = rows.iter().map(|l| l.name.as_str()).collect();
    // Adding a level shows it; "below" goes under the level shown.
    assert_eq!(names, ["Level 2", "Level 3", "Ground floor"], "top first");
    assert_eq!(rows[0].meta, "+10 ft");
    let id = place(&mut f);
    f.session.selection_mut().set([id]);
    let top = rows[0].index;
    f.send(Intent::SwitchLevel(rows[2].index));
    assert_eq!(status(&mut f), "Level: Ground floor");
    assert!(f.session.selection().is_empty());
    f.session.selection_mut().set([id]);
    f.send(Intent::SwitchLevel(top));
    assert_eq!(status(&mut f), "Level: Level 2");
    assert!(f.session.selection().is_empty());
    assert!(f.session.level_rows()[0].current);
    f.send(Intent::RenameLevel(" Attic ".into()));
    assert_eq!(f.session.level_fields().name, "Attic");
    f.send(Intent::RemoveLevel);
    assert_eq!(status(&mut f), "Removed Attic");
    assert_eq!(f.session.level_rows().len(), 2);
}

#[test]
fn typed_level_heights_take_a_decimal_comma_and_wrong_text_shows_the_values_again() {
    let mut f = Fixture::new();
    let revision = f.session.levels_revision();
    f.send(Intent::SetLevelHeights {
        elevation: "2,5".into(),
        height: "12".into(),
    });
    assert_eq!(status(&mut f), "Floor at 2.5, 12 high");
    let fields = f.session.level_fields();
    assert_eq!(
        (fields.elevation.as_str(), fields.height.as_str()),
        ("2.5", "12")
    );
    assert_eq!(fields.unit, "ft");
    f.send(Intent::SetLevelHeights {
        elevation: "high".into(),
        height: "12".into(),
    });
    assert_eq!(status(&mut f), "Type numbers for the floor and the height");
    assert_eq!(f.session.level_fields().elevation, "2.5");
    assert!(
        f.session.levels_revision() > revision + 1,
        "the fields are shown again"
    );
}

#[test]
fn the_selection_moves_to_another_level() {
    let mut f = Fixture::new();
    f.send(Intent::AddLevel { below: false });
    let ground = f.session.level_rows()[1].index;
    let upper = f.session.level_rows()[0].index;
    f.send(Intent::MoveSelectionToLevel(upper));
    assert_eq!(
        status(&mut f),
        "Select objects, a floor, path, wall or light first"
    );
    let id = place(&mut f);
    f.session.selection_mut().set([id]);
    // The new level shows: the object is on it.
    f.send(Intent::MoveSelectionToLevel(upper));
    assert_eq!(status(&mut f), "Already on Level 2");
    f.send(Intent::MoveSelectionToLevel(ground));
    assert_eq!(status(&mut f), "Moved 1 to Ground floor");
    assert!(f.session.selection().is_empty());
    assert!(
        f.session.document().scene().objects.is_empty(),
        "gone from here"
    );
}

#[test]
fn removing_the_terrain_asks_first() {
    let mut f = Fixture::new();
    f.send(Intent::RemoveTerrain);
    assert_eq!(status(&mut f), "Ground floor has no terrain");
    terrain::ensure_terrain(f.session.document_mut().editor_mut(), Surface::Ground).unwrap();
    let asked = f.send(Intent::RemoveTerrain);
    assert_eq!(
        asked,
        vec![Event::AskRemoveTerrain {
            level: "Ground floor".into()
        }]
    );
    f.send(Intent::Answer(Answer::RemoveTerrain(false)));
    assert!(f.session.document().scene().terrain.is_some(), "kept");
    f.send(Intent::RemoveTerrain);
    f.send(Intent::Answer(Answer::RemoveTerrain(true)));
    assert_eq!(
        status(&mut f),
        "Removed the terrain of Ground floor – it is transparent now"
    );
    assert!(f.session.document().scene().terrain.is_none());
}

#[test]
fn the_objects_layer_stays_the_target_when_its_role_changes() {
    let mut f = Fixture::new();
    // Never picked: the first Objects layer is the target.
    f.send(Intent::SetLayerKind(LayerKind::Gm));
    let target = f.session.target_layer().expect("still a target");
    assert_eq!(target.name, "Objects");
    assert_eq!(LAYER_KINDS[target.kind], LayerKind::Gm, "a GM layer now");
    place(&mut f);
    assert_eq!(
        f.session.layer_rows()[2].count,
        "1 object",
        "new objects still go there"
    );
}
